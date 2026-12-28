//! 決定版と棚 (ADR 0017)。relay.rs と同じく、本物の Worker のコードを Node で動かして往復させる。

use crate::relay::{HOUR, Rig, http, kai, rig, start};
use kai_core::geom::{Material, Primitive};
use kai_core::model::Recipe;
use kai_core::service::{About, JobOptions, ReviewParams};
use kai_core::{Edit, Kai, PreviewRenderer, PreviewRequest, tools};
use serde_json::{Value, json};
use std::process::Command;
use std::sync::Arc;

/// 表紙を返す描画
struct Painter;
impl PreviewRenderer for Painter {
    fn render_world(&self, _: &kai_core::world::WorldRequest) -> kai_core::Result<kai_core::world::WorldImage> {
        unreachable!()
    }
    fn render(&self, _: &PreviewRequest) -> kai_core::Result<Vec<u8>> {
        Ok(b"\x89PNG cover".to_vec())
    }
    fn shader(&self) -> &'static str {
        "// シェーダー"
    }
}

/// 形を変えた次の版
fn revise(r: &Rig, x: f32) -> String {
    let recipe = Recipe { primitive: Primitive::Box { size: [x, 1.0, 1.0] }, material: Material::default() };
    r.b.kai.revise_primitive(&r.b.store, &Edit::default(), &r.made.asset_id, recipe, About::note("次の形")).unwrap().revision_id
}
fn export(r: &Rig, revs: &[&str]) -> String {
    let p: ReviewParams = serde_json::from_value(json!({"revision_ids": revs, "frames": 0})).unwrap();
    r.ui.export_review(&r.b.store, p, JobOptions::default()).unwrap().id
}
fn send(r: &Rig, job: &str) -> kai_core::Result<Value> {
    r.ui.send_to_shelf(&r.b.store, job, None)
}
fn list(r: &Rig, cookie: &str) -> Vec<Value> {
    r.phone("GET", "/api/shelf", cookie, &json!({})).json()["items"].as_array().unwrap().clone()
}
/// 決めて、書き出して、送る。
fn shelve(r: &Rig, rev: &str) -> Value {
    r.ui.set_final(&r.b.store, &r.made.asset_id, Some(rev), r.b.store.final_seq(&r.made.asset_id).unwrap()).unwrap();
    send(r, &export(r, &[rev])).unwrap()
}
fn id(v: &Value) -> String {
    v["shelf_id"].as_str().unwrap().into()
}

// Integrity: INV-003, INV-015
#[test]
fn only_a_person_decides_and_undo_leaves_the_decision_alone() {
    let r = rig();
    let (s, asset, one) = (&r.b.store, r.made.asset_id.as_str(), r.made.revision_id.as_str());
    let two = revise(&r, 3.0);
    for origin in ["mcp", "cli"] {
        let k = kai(&r.b, origin, &r.wire);
        assert_eq!(k.set_final(s, asset, Some(one), 0).unwrap_err().code, "not_allowed");
        assert_eq!(k.remove_from_shelf(&format!("shf_{}", "0".repeat(32))).unwrap_err().code, "not_allowed");
    }
    assert_eq!(s.last_final(asset).unwrap(), None);

    let now = || s.last_final(asset).unwrap().unwrap().revision_id;
    r.ui.set_final(s, asset, Some(one), 0).unwrap();
    r.ui.undo(s, None).unwrap();
    assert_eq!(now().as_deref(), Some(one));
    r.ui.redo(s, None).unwrap();
    // 見ていた番号が古ければ、先に決めた人を優先する
    assert_eq!(r.ui.set_final(s, asset, Some(&two), 0).unwrap_err().code, "conflict");
    r.ui.set_final(s, asset, Some(&two), 1).unwrap();
    assert_eq!(now().as_deref(), Some(two.as_str()));
    let seen = tools::call(&r.ai, "scene_inspect", json!({"project": "試作"})).unwrap().value;
    assert_eq!((seen["finals"].as_array().unwrap().len(), seen["finals"][0]["revision_id"].as_str()), (1, Some(two.as_str())));
    r.ui.set_final(s, asset, None, 2).unwrap();
    assert_eq!(now(), None);
    assert_eq!(r.ui.inspect_scene(s).unwrap()["finals"], json!([]));

    // 最後の記録が壊れていたら、前の決定で代用しない。人は決め直せる
    std::fs::write(s.path(&format!("finals/{asset}/000003.json")).unwrap(), "{").unwrap();
    assert_eq!(s.last_final(asset).unwrap_err().code, "corrupt");
    r.ui.set_final(s, asset, Some(one), 3).unwrap();
    assert_eq!(now().as_deref(), Some(one));
}

// Integrity: INV-010
#[test]
fn only_the_final_goes_to_the_shelf_and_private_data_stays_home() {
    let r = rig();
    let (one, two) = (r.made.revision_id.clone(), revise(&r, 3.0));
    let job = export(&r, &[&one]);
    assert_eq!(send(&r, &job).unwrap_err().code, "not_final");
    r.ui.set_final(&r.b.store, &r.made.asset_id, Some(&one), 0).unwrap();
    // 決めただけでは何も送らない
    assert!(r.wire.sent.lock().unwrap().is_empty());
    // 決定版は先頭でなければならない
    assert_eq!(send(&r, &export(&r, &[&two, &one])).unwrap_err().code, "not_final");
    let ask = |k: &Kai| tools::call(k, "shelf_send", json!({"project": "試作", "job_id": job})).map(|o| o.value).map_err(|e| e.code);
    assert_eq!(ask(&r.ai).unwrap_err(), "not_allowed");
    assert!(r.wire.sent.lock().unwrap().is_empty());
    r.ui.relay_allow_ai(true).unwrap();
    assert!(ask(&r.ai).unwrap()["url"].as_str().unwrap().starts_with("https://kai.test/s/shf_"));

    let sent = r.wire.sent.lock().unwrap().iter().fold(String::new(), |a, (p, b)| a + p + &String::from_utf8_lossy(b));
    let key = r.wire.config.lock().unwrap().clone().unwrap().key;
    let root = r.b.store.root().to_string_lossy().into_owned();
    for secret in ["ひみつの依頼文", &root, &job, &key, &r.made.asset_id] {
        assert!(!sent.contains(secret), "{secret}");
    }
    // 書き出した後で変わったファイルは送らない
    let path = r.b.store.job(&job).unwrap().result.unwrap()["path"].as_str().unwrap().to_string();
    std::fs::write(r.b.store.path(&path).unwrap(), "別の中身").unwrap();
    r.wire.sent.lock().unwrap().clear();
    assert_eq!(send(&r, &job).unwrap_err().code, "conflict");
    assert!(r.wire.sent.lock().unwrap().is_empty());
}

// Integrity: INV-004
#[test]
fn a_new_final_replaces_the_old_one_only_when_it_has_all_arrived() {
    let mut r = rig();
    r.ui = kai(&r.b, "ui", &r.wire).with_renderer(Arc::new(Painter));
    let cookie = r.pair();
    let one = shelve(&r, &r.made.revision_id);
    let path = format!("/s/{}", id(&one));
    assert!(r.phone("GET", &path, &cookie, &json!({})).text().contains("棚へ戻る"));
    assert_eq!(r.phone("GET", &format!("{path}/cover"), &cookie, &json!({})).body, b"\x89PNG cover");
    let group = |id: &str, g: &str| r.phone("PUT", &format!("/api/shelf/{id}/group"), &cookie, &json!({"group": g})).status;
    assert_eq!((group(&id(&one), " 車 "), group(&id(&one), &"あ".repeat(41))), (200, 400));
    assert_eq!(r.phone("POST", &format!("{path}/reply"), &cookie, &r.reply()).status, 200);
    assert_eq!(r.ui.receive_replies(&[]).unwrap()["received"].as_array().unwrap().len(), 1);

    let two = revise(&r, 3.0);
    r.ui.set_final(&r.b.store, &r.made.asset_id, Some(&two), 1).unwrap();
    let job = export(&r, &[&two, &r.made.revision_id]);
    *r.wire.fail_at.lock().unwrap() = Some(r.wire.sent.lock().unwrap().len() + 2);
    assert_eq!(send(&r, &job).unwrap_err().code, "offline");
    *r.wire.fail_at.lock().unwrap() = None;
    assert_eq!(list(&r, &cookie)[0]["id"], one["shelf_id"], "途中で切れたら、前の版のまま");
    let done = send(&r, &job).unwrap();
    let n = r.wire.sent.lock().unwrap().len();
    assert_eq!(send(&r, &job).unwrap(), done);
    assert_eq!(r.wire.sent.lock().unwrap().len(), n + 1, "2 度目は中身を送り直さない");
    let items = list(&r, &cookie);
    assert_eq!((items.len(), &items[0]["id"], items[0]["group"].as_str()), (1, &done["shelf_id"], Some("車")));
    assert_eq!(items[0]["about"]["number"], 2);
    assert_eq!(r.phone("GET", &path, &cookie, &json!({})).status, 404);
    assert_eq!(r.phone("POST", &format!("{path}/reply"), &cookie, &r.reply()).status, 410);
    // 棚は 1 つ分だけ (中身 1 部分と表紙) を残す
    assert_eq!(r.advance(0)["objects"], 2);

    // 古い決定の送信が遅れて届いても、棚を戻さない
    let key = r.wire.config.lock().unwrap().clone().unwrap().key;
    let old = json!({"digest": "0".repeat(64), "item": items[0]["item"], "size": 1, "cover": 0, "seq": 1,
        "about": {"project": "a", "model": "b", "number": 1, "note": "", "size": [1, 1, 1], "triangles": 1, "status": "pass"}});
    let h = [("Authorization", format!("Bearer {key}")), ("Content-Type", "application/json".into())];
    let h: Vec<(&str, &str)> = h.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let late = http(r.port, "PUT", &format!("/api/pc/shelf/shf_{}", "1".repeat(32)), &h, old.to_string().as_bytes());
    assert_eq!((late.status, late.json()["error"]["code"].as_str()), (409, Some("conflict")));
}

// Integrity: INV-004, INV-015
#[test]
fn the_shelf_keeps_a_model_until_a_person_takes_it_off() {
    let r = rig();
    let cookie = r.pair();
    let one = shelve(&r, &r.made.revision_id);
    let state = r.b.store.load().unwrap().state;
    // 期限のあるレビューと違い、ずっと残る
    r.advance(100 * 24 * HOUR);
    assert_eq!(list(&r, &cookie).len(), 1);
    // 決定版を外しても、棚の写しは残る
    r.ui.set_final(&r.b.store, &r.made.asset_id, None, 1).unwrap();
    assert_eq!(r.ui.relay_state().unwrap()["shelf"].as_array().unwrap().len(), 1);

    // R2 の削除に失敗しても、すぐ見えなくなり、後で消える
    http(r.port, "POST", "/__test/r2?fail=1", &[], b"");
    assert_eq!(r.phone("DELETE", &format!("/api/shelf/{}", id(&one)), &cookie, &json!({})).status, 200);
    assert_eq!(r.phone("GET", &format!("/s/{}", id(&one)), &cookie, &json!({})).status, 404);
    assert_eq!((list(&r, &cookie).len(), r.advance(0)["objects"].as_u64()), (0, Some(1)));
    http(r.port, "POST", "/__test/r2?fail=0", &[], b"");
    assert_eq!(r.advance(11 * 60_000)["objects"], 0);
    // PC の作品は変わらず、同じ依頼では復活しない。新しい依頼なら置ける
    assert_eq!(r.b.store.load().unwrap().state, state);
    r.ui.set_final(&r.b.store, &r.made.asset_id, Some(&r.made.revision_id), 2).unwrap();
    let job = export(&r, &[&r.made.revision_id]);
    let again = r.ui.send_to_shelf(&r.b.store, &job, Some("a")).unwrap();
    r.ui.remove_from_shelf(&id(&again)).unwrap();
    assert_eq!(r.ui.send_to_shelf(&r.b.store, &job, Some("a")).unwrap_err().code, "gone");
    r.ui.send_to_shelf(&r.b.store, &job, Some("b")).unwrap();

    // 全部届かなかった送信は、1 日で消える
    *r.wire.fail_at.lock().unwrap() = Some(r.wire.sent.lock().unwrap().len() + 3);
    assert_eq!(r.ui.send_to_shelf(&r.b.store, &job, Some("c")).unwrap_err().code, "offline");
    assert_eq!(r.advance(0)["objects"], 2);
    assert_eq!(r.advance(25 * HOUR)["objects"], 1);
}

/// 部分ごとに送る順番を試すため、PC の口を直接呼ぶ。
fn pc(r: &Rig, method: &str, path: &str, kind: &str, body: &[u8]) -> u16 {
    let key = format!("Bearer {}", r.wire.config.lock().unwrap().clone().unwrap().key);
    http(r.port, method, &format!("/api/pc/shelf/{path}"), &[("Authorization", &key), ("Content-Type", kind)], body).status
}
/// 中身まで送り、確定はしない。
fn begin(r: &Rig, up: &str, seq: u64) -> u16 {
    let about = json!({"digest": "0".repeat(64), "item": "a".repeat(64), "size": 5, "cover": 0, "seq": seq,
        "about": {"project": "作品", "model": "箱", "number": 1, "note": "", "size": [1, 1, 1], "triangles": 1, "status": "pass"}});
    match pc(r, "PUT", up, "application/json", about.to_string().as_bytes()) {
        200 => pc(r, "PUT", &format!("{up}/0"), "application/octet-stream", b"hello"),
        other => other,
    }
}
fn ready(r: &Rig, up: &str) -> u16 {
    pc(r, "POST", &format!("{up}/ready"), "application/json", b"{}")
}

// Integrity: INV-004, INV-015
#[test]
fn a_late_upload_does_not_bring_back_what_a_person_removed() {
    let r = rig();
    let cookie = r.pair();
    let up = |n: u32| format!("shf_{n:032}");
    let ids = || list(&r, &cookie).iter().map(|x| x["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let remove = |n: u32| r.phone("DELETE", &format!("/api/shelf/{}", up(n)), &cookie, &json!({})).status;

    // 決定 1 を送りかけのまま、決定 2 を置いて、外す。遅れて届いた 1 は、確定も、送り始めるのも断る
    assert_eq!((begin(&r, &up(1), 1), begin(&r, &up(2), 2), ready(&r, &up(2)), remove(2)), (200, 200, 200, 200));
    assert_eq!((ready(&r, &up(1)), begin(&r, &up(3), 1), ids().len()), (410, 409, 0));
    // 同じ決定を置き直すのは、新しい依頼ならできる。外す前からの送りかけは、後から出てこない
    assert_eq!((begin(&r, &up(4), 2), ready(&r, &up(4)), begin(&r, &up(5), 2), remove(4)), (200, 200, 200, 200));
    assert_eq!((ready(&r, &up(5)), ready(&r, &up(4)), ids().len()), (410, 410, 0));
    // もっと新しい決定は置ける
    assert_eq!((begin(&r, &up(6), 3), ready(&r, &up(6)), ids()), (200, 200, vec![up(6)]));
    // 替わる前の版を外そうとしても、外れていないものを「外した」と答えない
    assert_eq!((begin(&r, &up(7), 4), ready(&r, &up(7)), remove(6), pc(&r, "DELETE", &up(6), "", b"")), (200, 200, 410, 410));
    assert_eq!(ids(), [up(7)]);
    // 送りかけをやめても棚は変わらない。外す操作は、送り直しても成功
    assert_eq!((begin(&r, &up(8), 5), pc(&r, "DELETE", &up(8), "", b""), ids()), (200, 200, vec![up(7)]));
    assert_eq!((remove(7), remove(7), r.advance(0)["objects"].as_u64()), (200, 200, Some(0)));
}

// Integrity: INV-010
#[test]
fn strangers_cannot_see_or_change_the_shelf() {
    let r = rig();
    let one = id(&shelve(&r, &r.made.revision_id));
    let cookie = r.pair();
    let none = format!("shf_{}", "0".repeat(32));
    for (m, p) in [
        ("GET", "/api/shelf".to_string()),
        ("GET", format!("/s/{one}/cover")),
        ("DELETE", format!("/api/shelf/{one}")),
        ("PUT", format!("/api/shelf/{one}/group")),
        ("POST", format!("/s/{one}/reply")),
    ] {
        assert_eq!(r.phone(m, &p, "", &json!({"group": "x"})).status, 401, "{m} {p}");
        if m != "GET" {
            let h = [("Origin", "https://evil.example"), ("Content-Type", "application/json"), ("Cookie", cookie.as_str())];
            assert_eq!(http(r.port, m, &p, &h, b"{\"group\":\"x\"}").status, 403, "{m} {p}");
        }
    }
    // ある物も無い物も、未登録の相手には同じ答え
    let (a, b) = (r.phone("GET", &format!("/s/{one}"), "", &json!({})), r.phone("GET", &format!("/s/{none}"), "", &json!({})));
    assert_eq!((a.status, a.text()), (401, b.text()));
    assert_eq!(list(&r, &cookie).len(), 1);
    let sw = r.phone("GET", "/sw.js", "", &json!({}));
    assert!(sw.status == 200 && sw.header("content-type").unwrap().starts_with("text/javascript"));
}

/// いま配置してある Worker の表と中身を、新しい Worker がそのまま使えるか。
#[test]
fn devices_reviews_and_replies_survive_the_update() {
    let mut r = rig();
    let db = r.b.dir.path().join("old.db");
    let review = format!("shr_{}", "a".repeat(32));
    let script = r#"
const {DatabaseSync}=require("node:sqlite"),{createHash}=require("node:crypto"),d=new DatabaseSync(process.argv[1]),t=Date.now(),D=86400000;
d.exec(`CREATE TABLE reviews(id TEXT PRIMARY KEY,digest TEXT NOT NULL,title TEXT NOT NULL,size INTEGER NOT NULL,created INTEGER NOT NULL,expires INTEGER NOT NULL,state TEXT NOT NULL);
CREATE TABLE chunks(review TEXT NOT NULL,n INTEGER NOT NULL,body BLOB NOT NULL,PRIMARY KEY(review,n));
CREATE TABLE replies(id TEXT PRIMARY KEY,review TEXT NOT NULL,body TEXT NOT NULL,at INTEGER NOT NULL);
CREATE TABLE devices(id TEXT PRIMARY KEY,hash TEXT NOT NULL UNIQUE,name TEXT NOT NULL,created INTEGER NOT NULL,seen INTEGER NOT NULL);
CREATE TABLE code(one INTEGER PRIMARY KEY CHECK(one=1),hash TEXT NOT NULL,expires INTEGER NOT NULL,tries INTEGER NOT NULL);`);
const id=process.argv[2];
d.prepare("INSERT INTO reviews VALUES(?,?,?,?,?,?,'ready')").run(id,"0".repeat(64),"前のレビュー",5,t,t+D);
d.prepare("INSERT INTO chunks VALUES(?,0,?)").run(id,Buffer.from("hello"));
d.prepare("INSERT INTO replies VALUES(?,?,?,?)").run("rpl_"+"b".repeat(32),id,"{}",t);
d.prepare("INSERT INTO devices VALUES(?,?,?,?,?)").run("dev_"+"c".repeat(32),createHash("sha256").update("d".repeat(64)).digest("hex"),"iPhone",t,t);
"#;
    let made = Command::new("node").args(["--no-warnings", "-e", script]).arg(&db).arg(&review).output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let hash = r.ui.relay_settings().unwrap()["key_hash"].as_str().unwrap().to_string();
    let cookie = format!("__Host-kai={}", "d".repeat(64));

    // R2 が無くても、レビューは使えて、棚だけが理由を返す
    for r2 in [false, true] {
        let (node, port) = start(&hash, Some(&db), r2);
        let mut old = std::mem::replace(&mut r.node, node);
        let _ = (old.kill(), old.wait());
        r.port = port;
        *r.wire.port.lock().unwrap() = Some(port);
        assert_eq!(r.phone("GET", &format!("/r/{review}"), &cookie, &json!({})).text(), "hello");
        assert!(r.phone("GET", "/", &cookie, &json!({})).text().contains("前のレビュー"));
        let s = r.ui.relay_state().unwrap();
        assert_eq!(
            (s["waiting_replies"].as_u64(), s["devices"].as_array().unwrap().len(), s["shelf_ready"].as_bool()),
            (Some(1), 1, Some(r2))
        );
        r.ui.set_final(&r.b.store, &r.made.asset_id, Some(&r.made.revision_id), r.b.store.final_seq(&r.made.asset_id).unwrap()).unwrap();
        let sent = send(&r, &export(&r, &[&r.made.revision_id])).map_err(|e| e.code);
        assert_eq!(sent.is_ok(), r2, "{sent:?}");
        if !r2 {
            assert_eq!(sent.unwrap_err(), "unavailable");
        }
    }
}

// Integrity: INV-006
#[cfg(windows)]
#[test]
fn decisions_are_not_written_through_a_junction() {
    let r = rig();
    let outside = r.b.dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    let link = r.b.store.root().join("finals");
    assert!(Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&link).arg(&outside).output().unwrap().status.success());
    let e = r.ui.set_final(&r.b.store, &r.made.asset_id, Some(&r.made.revision_id), 0).unwrap_err();
    assert_eq!(e.code, "path_denied");
    assert_eq!(r.ui.open_project("試作").err().unwrap().code, "path_denied");
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    std::fs::remove_dir(link).unwrap();
}
