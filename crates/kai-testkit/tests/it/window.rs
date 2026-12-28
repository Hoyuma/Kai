//! 窓 (ADR 0021、CONTRACTS §16)。世界を棚へ出す・外す・見回す画面を、本物の Worker のコードと往復させる。

use crate::relay::{Rig, http, kai, rig, start};
use kai_core::window::{Panorama, PanoramaRequest};
use kai_core::world::WorldOp;
use kai_core::{Edit, Kai, PreviewRenderer, PreviewRequest, Result, tools};
use serde_json::{Value, json};
use std::process::Command;
use std::sync::{Arc, Mutex};

/// 頼まれた場所の数だけ、JPEG の印を付けた仮の絵を返す
#[derive(Default)]
struct Painter(Mutex<Vec<usize>>);
impl PreviewRenderer for Painter {
    fn render_world(&self, _: &kai_core::world::WorldRequest) -> Result<kai_core::world::WorldImage> {
        unreachable!()
    }
    fn render(&self, _: &PreviewRequest) -> Result<Vec<u8>> {
        Ok(b"\x89PNG cover".to_vec())
    }
    fn shader(&self) -> &'static str {
        "// シェーダー"
    }
    fn panorama(&self, r: &PanoramaRequest) -> Result<Vec<Panorama>> {
        self.0.lock().unwrap().push(r.views.len());
        let side = |i: u8| vec![0xff, 0xd8, i];
        Ok(r.views.iter().map(|_| Panorama { faces: (0..6).map(side).collect(), flat: side(9) }).collect())
    }
}

const SECRET_X: f32 = 123.456;
fn camera(name: &str) -> WorldOp {
    serde_json::from_value(
        json!({"op": "set_camera", "name": name, "location": [SECRET_X, 2, 9], "look_at": [0, 1, 0], "focal_length_mm": 77.7}),
    )
    .unwrap()
}
struct Stage {
    r: Rig,
    painter: Arc<Painter>,
    world: String,
}
impl Stage {
    fn new() -> Self {
        let mut r = rig();
        let painter = Arc::new(Painter::default());
        r.ui = kai(&r.b, "ui", &r.wire).with_renderer(painter.clone());
        let world = r.ui.create_world(&r.b.store, &Edit::default(), "雪の</script>峠").unwrap().world_id;
        Self { r, painter, world }
    }
    fn edit(&self, ops: &[WorldOp]) {
        self.r.ui.edit_world(&self.r.b.store, &Edit::default(), &self.world, ops).unwrap();
    }
    fn generation(&self) -> u64 {
        self.r.ui.world(&self.r.b.store, &self.world).unwrap().0.generation
    }
    fn send(&self, k: &Kai) -> Result<Value> {
        k.send_world(&self.r.b.store, &self.world, self.generation(), None)
    }
    fn list(&self, cookie: &str) -> Vec<Value> {
        self.r.phone("GET", "/api/shelf", cookie, &json!({})).json()["items"].as_array().unwrap().clone()
    }
}
fn id(v: &Value) -> String {
    v["shelf_id"].as_str().unwrap().into()
}

// Integrity: INV-003, INV-018
#[test]
fn only_a_person_puts_a_world_out_and_only_pictures_leave() {
    let s = Stage::new();
    let (r, sent) = (&s.r, || s.r.wire.sent.lock().unwrap().len());
    // 許可があっても、AI と CLI からは出せない。ツールにも口が無い
    r.ui.relay_allow_ai(true).unwrap();
    for origin in ["mcp", "cli"] {
        assert_eq!(s.send(&kai(&r.b, origin, &r.wire).with_renderer(s.painter.clone())).unwrap_err().code, "not_allowed");
    }
    let e = tools::call(&r.ai, "shelf_send", json!({"project": "試作", "world_id": s.world})).map(|o| o.value).unwrap_err();
    assert_eq!(e.code, "invalid_argument");
    assert_eq!(s.send(&r.ui).unwrap_err().code, "invalid_argument", "立つ場所が無い");
    s.edit(&[
        camera("最初"),
        camera("谷の<b>見晴らし"),
        WorldOp::Place {
            asset_id: r.made.asset_id.clone(),
            revision_id: None,
            name: Some("ひみつの置き物".into()),
            location: [SECRET_X, 0.0, 0.0],
            rotation_deg: [0.0; 3],
            scale: None,
            snap: None,
            parent: None,
        },
    ]);
    // 見ていた後に変わった世界は出さない
    let seen = s.generation();
    s.edit(&[camera("後から")]);
    assert_eq!(r.ui.send_world(&r.b.store, &s.world, seen, None).unwrap_err().code, "conflict");
    assert_eq!((sent(), s.painter.0.lock().unwrap().len()), (0, 0), "断るまでに、送りも描きもしない");

    let before = r.b.store.load().unwrap();
    let done = s.send(&r.ui).unwrap();
    assert_eq!((done["places"].as_array().unwrap().len(), done["left_out"].as_u64()), (3, Some(0)));
    let all = r.wire.sent.lock().unwrap().iter().fold(String::new(), |a, (p, b)| a + p + &String::from_utf8_lossy(b));
    let state = r.ui.world(&r.b.store, &s.world).unwrap().1;
    let key = r.wire.config.lock().unwrap().clone().unwrap().key;
    let root = r.b.store.root().to_string_lossy().into_owned();
    for secret in
        ["123.45", "77.7", "ひみつ", "箱", "ast_", "rev_", "nod_", "elevation", "location", &root, &key, &s.world, &state.cameras[0].id]
    {
        assert!(!all.contains(secret), "{secret}");
    }
    assert_eq!(r.b.store.load().unwrap().project, before.project, "出しても、作品は変わらない");

    // 届いた画面は外と通信せず、名前は文字のまま。表紙は JPEG
    let cookie = r.pair();
    let get = |p: &str| r.phone("GET", p, &cookie, &json!({}));
    let html = get(&format!("/s/{}", id(&done))).text();
    assert_eq!((html.matches("<script").count(), html.matches("</script>").count()), (2, 2));
    for bad in ["http://", "https://", "fetch(", "XMLHttpRequest", "WebSocket", "sendBeacon", "import(", "KAI_DATA", "<b>見晴らし"] {
        assert!(!html.contains(bad), "{bad}");
    }
    assert!(html.contains("default-src 'none'") && !html.contains("connect-src"));
    let data: Value = serde_json::from_str(html.split("id=\"data\">").nth(1).unwrap().split("</script>").next().unwrap()).unwrap();
    assert_eq!((data["world"].as_str(), data["places"][1]["name"].as_str()), (Some("雪の</script>峠"), Some("谷の<b>見晴らし")));
    let mut keys: Vec<&String> = data["places"][0].as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["faces", "flat", "name", "pitch"]);
    let cover = get(&format!("/s/{}/cover", id(&done)));
    assert_eq!((cover.status, cover.header("content-type")), (200, Some("image/jpeg")));
    let item = &s.list(&cookie)[0];
    assert_eq!((item["about"]["kind"].as_str(), item["about"]["places"].as_array().unwrap().len()), (Some("world"), 3));
}

// Integrity: INV-004, INV-018
#[test]
fn a_world_taken_off_does_not_come_back_from_an_older_upload() {
    let s = Stage::new();
    let (r, cookie) = (&s.r, s.r.pair());
    // 9 か所あれば、使用中のカメラを先頭に 8 か所を入れて、残りの数を伝える
    s.edit(&(1..=9).map(|i| camera(&format!("場所 {i}"))).collect::<Vec<_>>());
    let last = r.ui.world(&r.b.store, &s.world).unwrap().1.cameras[8].id.clone();
    s.edit(&[serde_json::from_value(json!({"op": "use_camera", "camera_id": last})).unwrap()]);
    let one = s.send(&r.ui).unwrap();
    assert_eq!(
        (one["places"][0].as_str(), one["places"].as_array().unwrap().len(), one["left_out"].as_u64()),
        (Some("場所 9"), 8, Some(1))
    );
    let old = r.wire.sent.lock().unwrap().iter().find(|(p, _)| p.starts_with("PUT /api/pc/shelf")).unwrap().1.clone();

    // 途中で切れたら前のまま。全部届くと、同じ世界の 1 つに替わる
    s.edit(&[WorldOp::Rename { name: "春の峠".into() }]);
    *r.wire.fail_at.lock().unwrap() = Some(r.wire.sent.lock().unwrap().len() + 3);
    assert_eq!(s.send(&r.ui).unwrap_err().code, "offline");
    *r.wire.fail_at.lock().unwrap() = None;
    assert_eq!(s.list(&cookie)[0]["id"], one["shelf_id"]);
    // 時計が進んでから同じ依頼を送り直しても、途中で切れた送信の続きになる
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let resumed = s.send(&r.ui).unwrap();
    assert_eq!(s.list(&cookie)[0]["id"], resumed["shelf_id"]);
    let two = r.ui.send_world(&r.b.store, &s.world, s.generation(), Some("もう一度")).unwrap();
    let now = s.list(&cookie);
    assert_eq!((now.len(), &now[0]["id"], now[0]["about"]["model"].as_str()), (1, &two["shelf_id"], Some("春の峠")));

    // 人が外した後は、古い世代の送信も、同じ依頼の送り直しも戻さない
    let drawn = s.painter.0.lock().unwrap().len();
    assert_eq!(r.ai.remove_from_shelf(&id(&two)).unwrap_err().code, "not_allowed");
    assert_eq!(r.phone("DELETE", &format!("/api/shelf/{}", id(&two)), &cookie, &json!({})).status, 200);
    let key = format!("Bearer {}", r.wire.config.lock().unwrap().clone().unwrap().key);
    let h = [("Authorization", key.as_str()), ("Content-Type", "application/json")];
    let late = http(r.port, "PUT", &format!("/api/pc/shelf/shf_{}", "1".repeat(32)), &h, &old);
    assert_eq!((late.status, late.json()["error"]["code"].as_str()), (409, Some("conflict")));
    assert_eq!(r.ui.send_world(&r.b.store, &s.world, s.generation(), Some("もう一度")).unwrap_err().code, "gone");
    assert_eq!((s.list(&cookie).len(), r.advance(0)["objects"].as_u64()), (0, Some(0)));
    // 人がもう一度押せば置ける
    r.ui.send_world(&r.b.store, &s.world, s.generation(), Some("新しい依頼")).unwrap();
    assert_eq!((s.list(&cookie).len(), s.painter.0.lock().unwrap().len()), (1, drawn + 2));
}

// Integrity: INV-010
#[test]
fn a_device_sees_and_removes_only_itself() {
    let r = rig();
    let (a, b) = (r.pair(), r.pair());
    let me = |c: &str| r.phone("GET", "/api/device", c, &json!({}));
    let v = me(&a).json();
    let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!((keys, v["name"].as_str()), (vec!["created", "name", "until"], Some("iPhone")));
    assert_eq!((me("").status, r.phone("DELETE", "/api/device", "", &json!({})).status), (401, 401));
    let evil = [("Origin", "https://evil.example"), ("Cookie", a.as_str())];
    assert_eq!(http(r.port, "DELETE", "/api/device", &evil, b"").status, 403);
    let bye = r.phone("DELETE", "/api/device", &a, &json!({}));
    assert!(bye.status == 200 && bye.header("set-cookie").unwrap().contains("Max-Age=0"));
    assert_eq!((me(&a).status, me(&b).status), (401, 200));
    assert_eq!(r.ui.relay_state().unwrap()["devices"].as_array().unwrap().len(), 1);
}

/// いま配信中の棚 (種類の書かれていない説明) を、新しい Worker がそのまま使えるか。
#[test]
fn the_shelf_in_use_survives_the_update() {
    let mut r = rig();
    let db = r.b.dir.path().join("old.db");
    let up = format!("shf_{}", "a".repeat(32));
    let script = r#"
const {DatabaseSync}=require("node:sqlite"),{createHash}=require("node:crypto"),d=new DatabaseSync(process.argv[1]),t=Date.now(),id=process.argv[2],item="e".repeat(64);
d.exec(`CREATE TABLE devices(id TEXT PRIMARY KEY,hash TEXT NOT NULL UNIQUE,name TEXT NOT NULL,created INTEGER NOT NULL,seen INTEGER NOT NULL);
CREATE TABLE shelf(item TEXT PRIMARY KEY,up TEXT NOT NULL UNIQUE,grp TEXT NOT NULL);
CREATE TABLE ups(id TEXT PRIMARY KEY,item TEXT NOT NULL,digest TEXT NOT NULL,size INTEGER NOT NULL,cover INTEGER NOT NULL,seq INTEGER NOT NULL,about TEXT NOT NULL,created INTEGER NOT NULL,state TEXT NOT NULL,dirty INTEGER NOT NULL);
CREATE TABLE parts(up TEXT NOT NULL,n TEXT NOT NULL,PRIMARY KEY(up,n));
CREATE TABLE seen(item TEXT PRIMARY KEY,seq INTEGER NOT NULL);`);
d.prepare("INSERT INTO devices VALUES(?,?,?,?,?)").run("dev_"+"c".repeat(32),createHash("sha256").update("d".repeat(64)).digest("hex"),"iPhone",t,t);
d.prepare("INSERT INTO ups VALUES(?,?,?,5,0,2,?,?,'ready',1)").run(id,item,"0".repeat(64),JSON.stringify({project:"作品",model:"前の車",number:3,note:"",size:[1,2,3],triangles:9,status:"pass"}),t);
d.prepare("INSERT INTO shelf VALUES(?,?,?)").run(item,id,"車");
d.prepare("INSERT INTO seen VALUES(?,2)").run(item);
"#;
    let made = Command::new("node").args(["--no-warnings", "-e", script]).arg(&db).arg(&up).output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let hash = r.ui.relay_settings().unwrap()["key_hash"].as_str().unwrap().to_string();
    let (node, port) = start(&hash, Some(&db), true);
    let mut before = std::mem::replace(&mut r.node, node);
    let _ = (before.kill(), before.wait());
    r.port = port;
    *r.wire.port.lock().unwrap() = Some(port);

    let cookie = format!("__Host-kai={}", "d".repeat(64));
    let v = r.phone("GET", "/api/shelf", &cookie, &json!({})).json();
    let x = &v["items"][0];
    assert_eq!((x["id"].as_str(), x["group"].as_str(), x["about"]["number"].as_u64()), (Some(up.as_str()), Some("車"), Some(3)));
    assert!(x["about"].get("kind").is_none());
    assert_eq!(r.phone("DELETE", &format!("/api/shelf/{up}"), &cookie, &json!({})).status, 200);
}

/// 窓を知らない預かり先には、描く前に理由を返し、何も置かない。
#[test]
fn an_older_shelf_is_told_apart_before_drawing() {
    struct Old(Mutex<Vec<String>>);
    impl kai_core::relay::Link for Old {
        fn send(&self, _: &str, r: &kai_core::relay::Request) -> Result<(u16, Vec<u8>)> {
            self.0.lock().unwrap().push(r.method.into());
            Ok((200, json!({"shelf": [], "shelf_ready": true}).to_string().into_bytes()))
        }
        fn load(&self) -> Result<Option<kai_core::relay::Config>> {
            Ok(Some(kai_core::relay::Config { url: "https://kai.test".into(), key: "0".repeat(64), allow_ai: false, accept_asks: true }))
        }
        fn save(&self, _: Option<&kai_core::relay::Config>) -> Result<()> {
            unreachable!()
        }
    }
    let s = Stage::new();
    s.edit(&[camera("c")]);
    let old = Arc::new(Old(Mutex::default()));
    let k = Kai::new(s.r.b.kai.workspace.clone(), "ui").with_renderer(s.painter.clone()).with_link(old.clone());
    assert_eq!(s.send(&k).unwrap_err().code, "unsupported");
    assert_eq!((old.0.lock().unwrap().as_slice(), s.painter.0.lock().unwrap().len()), (["GET".to_string()].as_slice(), 0));
}
