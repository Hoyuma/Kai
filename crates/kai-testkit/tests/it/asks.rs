//! 依頼 (ADR 0021、CONTRACTS §19)。スマホから静止画を頼み、PC が描いて返すまでを、本物の Worker のコードと往復させる。

use crate::relay::{HOUR, Rig, Wire, http, kai, rig};
use kai_core::job::JobStatus;
use kai_core::movie::{MovieParams, Sequence, Shot};
use kai_core::relay::{Config, Link, Request};
use kai_core::store::sha256;
use kai_core::window::{Panorama, PanoramaRequest};
use kai_core::world::{WorldImage, WorldOp, WorldRequest};
use kai_core::{Edit, Kai, PreviewRenderer, PreviewRequest, Result};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 頼まれた大きさを覚え、1 MB を超える仮の絵を返す。`hold` の間は描き終わらない
#[derive(Default)]
struct Painter {
    drawn: Mutex<Vec<(u32, u32)>>,
    hold: AtomicBool,
    /// 動画を何枚描いたか。`roll` の間は、最後の 1 枚の前で待つ
    filmed: Mutex<u32>,
    roll: AtomicBool,
}
impl PreviewRenderer for Painter {
    fn render_world(&self, r: &WorldRequest) -> Result<WorldImage> {
        let n = {
            let mut d = self.drawn.lock().unwrap();
            d.push((r.width, r.height));
            d.len() as u8
        };
        while self.hold.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(WorldImage { png: [b"\x89PNG".as_slice(), &vec![n; 1_200_000]].concat(), linear: None, stats: json!({}), problems: vec![] })
    }
    fn sequence(&self, s: Sequence) -> Result<()> {
        for i in 0..s.count {
            // 待っている間も、中止を確かめに行く
            while i + 1 == s.count && self.roll.load(SeqCst) {
                (s.next)(i)?;
                std::thread::sleep(Duration::from_millis(5));
            }
            (s.next)(i)?;
            let px = [i as u8, 9, 9, 255].repeat((s.size[0] * s.size[1]) as usize);
            let png = kai_core::geom::Image::new(s.size[0], s.size[1], px).encode().unwrap().1;
            (s.done)(i, Shot { png, problems: vec![] })?;
            *self.filmed.lock().unwrap() += 1;
        }
        Ok(())
    }
    fn render(&self, _: &PreviewRequest) -> Result<Vec<u8>> {
        Ok(b"\x89PNG cover".to_vec())
    }
    fn shader(&self) -> &'static str {
        ""
    }
    fn panorama(&self, r: &PanoramaRequest) -> Result<Vec<Panorama>> {
        Ok(r.views.iter().map(|_| Panorama { faces: vec![vec![0xff, 0xd8]; 6], flat: vec![0xff, 0xd8] }).collect())
    }
}

const SECRET_X: f32 = 123.456;
fn camera(name: &str) -> WorldOp {
    serde_json::from_value(json!({"op": "set_camera", "name": name, "location": [SECRET_X, 2, 9], "look_at": [0, 1, 0]})).unwrap()
}
fn ask_id(n: u32) -> String {
    format!("ask_{n:032x}")
}
struct Stage {
    r: Rig,
    painter: Arc<Painter>,
    world: String,
    cookie: String,
    /// 棚に出してある窓
    up: String,
}
impl Stage {
    fn new() -> Self {
        let mut r = rig();
        let painter = Arc::new(Painter::default());
        r.ui = kai(&r.b, "ui", &r.wire).with_renderer(painter.clone()).with_heavy_lock(r.b.dir.path().join("heavy"));
        let world = r.ui.create_world(&r.b.store, &Edit::default(), "峠").unwrap().world_id;
        let cookie = r.pair();
        let mut s = Self { r, painter, world, cookie, up: String::new() };
        s.edit(&[camera("入口"), camera("谷")]);
        s.show();
        s
    }
    fn edit(&self, ops: &[WorldOp]) {
        self.r.ui.edit_world(&self.r.b.store, &Edit::default(), &self.world, ops).unwrap();
    }
    /// 今の世界を窓に出す。
    fn show(&mut self) {
        let seen = self.r.ui.world(&self.r.b.store, &self.world).unwrap().0;
        let v = self.r.ui.send_world(&self.r.b.store, &seen, None).unwrap();
        self.up = v["shelf_id"].as_str().unwrap().into();
    }
    fn body(&self) -> Value {
        json!({"up": self.up, "place": 1, "shape": "tall", "quality": "high"})
    }
    /// 頼む。(状態, 理由の種類)
    fn ask(&self, n: u32, body: &Value) -> (u16, String) {
        let a = self.r.phone("PUT", &format!("/api/asks/{}", ask_id(n)), &self.cookie, body);
        (a.status, a.json()["error"]["code"].as_str().unwrap_or("").into())
    }
    fn ok(&self, n: u32) {
        assert_eq!(self.ask(n, &self.body()), (200, String::new()));
    }
    fn act(&self, method: &str, n: u32, tail: &str) -> u16 {
        self.r.phone(method, &format!("/api/asks/{}{tail}", ask_id(n)), &self.cookie, &json!({})).status
    }
    fn list(&self) -> Value {
        self.r.phone("GET", "/api/shelf", &self.cookie, &json!({})).json()
    }
    /// スマホに見える依頼。(状態, 理由)
    fn seen(&self, n: u32) -> (String, String) {
        let v = self.list();
        let a = v["asks"].as_array().unwrap().iter().find(|a| a["id"] == ask_id(n).as_str()).cloned().unwrap_or_default();
        (a["state"].as_str().unwrap_or("").into(), a["reason"].as_str().unwrap_or("").into())
    }
    fn serve(&self, k: &Kai) -> Value {
        k.serve_asks(&[]).unwrap()
    }
    /// 動いているものが無くなるまで確かめる。
    fn finish(&self, k: &Kai) -> Vec<Value> {
        let (until, mut news) = (Instant::now() + Duration::from_secs(20), vec![]);
        loop {
            let v = self.serve(k);
            news.extend(v["news"].as_array().unwrap().clone());
            if v["active"] == false {
                return news;
            }
            assert!(Instant::now() < until, "終わらない: {news:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn stills(&self) -> Vec<kai_core::job::Job> {
        self.r.b.store.jobs().unwrap().into_iter().filter(|j| j.kind == "phone_still").collect()
    }
    fn drawn(&self) -> usize {
        self.painter.drawn.lock().unwrap().len()
    }
}
fn s(a: &str, b: &str) -> (String, String) {
    (a.into(), b.into())
}

// Integrity: INV-018, INV-021
#[test]
fn a_picture_asked_from_the_phone_is_the_same_on_both_sides() {
    let t = Stage::new();
    assert_eq!(t.list()["pc"], "closed", "PC がまだ確かめに来ていない");
    t.ok(1);
    assert_eq!(t.seen(1), s("waiting", ""));
    let sent = t.r.wire.sent.lock().unwrap().len();
    let news = t.finish(&t.r.ui);
    let states: Vec<&str> = news.iter().map(|n| n["state"].as_str().unwrap()).collect();
    assert_eq!(states, ["started", "done"]);
    assert_eq!((news[1]["world"].as_str(), news[1]["place"].as_str()), (Some("峠"), Some("谷")));

    // PC に残った絵と、スマホに届いた絵が同じ
    let file = std::fs::read(t.r.b.store.path(news[1]["path"].as_str().unwrap()).unwrap()).unwrap();
    let picture = t.r.phone("GET", &format!("/api/asks/{}/picture", ask_id(1)), &t.cookie, &json!({}));
    assert_eq!((picture.status, picture.header("content-type")), (200, Some("image/png")));
    let v = t.list();
    let a = &v["asks"][0];
    assert_eq!((sha256(&picture.body), a["sha256"].as_str()), (sha256(&file), Some(sha256(&file).as_str())));
    assert_eq!((v["pc"].as_str(), a["about"]["place"].as_str(), a["mine"].as_bool()), (Some("open"), Some("谷"), Some(true)));
    // 縦長で、選んだ場所のカメラから 1 枚だけ描いた。普通の処理として残る
    assert_eq!(*t.painter.drawn.lock().unwrap(), [(1080, 1920)]);
    let jobs = t.stills();
    let shown = t.r.b.store.window(&t.up).unwrap().unwrap();
    assert_eq!((jobs.len(), jobs[0].origin.as_str(), jobs[0].params["camera_id"].as_str()), (1, "phone", Some(shown.cameras[1].as_str())));

    // 場所とカメラの対応も、配置も、パスも、PC の外へ出ない
    let root = t.r.b.store.root().to_string_lossy().into_owned();
    let all = t.r.wire.sent.lock().unwrap().iter().fold(String::new(), |a, (p, b)| a + p + &String::from_utf8_lossy(b));
    for secret in ["123.45", "cameras", &shown.cameras[1], &t.world, &root, "derived/", &jobs[0].id] {
        assert!(!all.contains(secret), "{secret}");
    }
    assert!(t.r.wire.sent.lock().unwrap().len() > sent);
    // 終わったものは、確かめ直しても動かない
    assert_eq!(t.finish(&t.r.ui).len(), 0);
    t.r.advance(101_000);
    assert_eq!(t.list()["pc"], "closed", "しばらく来なければ、閉じている");
    // 終わった依頼は消せて、絵も消える。PC の絵は残る
    assert_eq!((t.act("DELETE", 1, ""), t.seen(1)), (200, s("", "")));
    assert_eq!(t.act("GET", 1, "/picture"), 404);
    assert_eq!(t.r.advance(0)["objects"], 2, "残るのは窓とその表紙だけ");
    assert!(t.r.b.store.path(news[1]["path"].as_str().unwrap()).unwrap().is_file());
}

// Integrity: INV-021
#[test]
fn only_the_choices_on_the_shelf_can_be_asked_by_a_registered_device() {
    let t = Stage::new();
    let with = |k: &str, v: Value| {
        let mut b = t.body();
        b[k] = v;
        t.ask(1, &b)
    };
    for (k, v) in [
        ("place", json!(8)),
        ("place", json!(2)),
        ("place", json!(-1)),
        ("place", json!("1")),
        ("shape", json!("huge")),
        ("shape", json!(["tall"])),
        ("quality", json!("draft")),
        ("up", json!("shf_x")),
        ("prompt", json!("もっと明るく")),
        ("width", json!(9999)),
        ("retry", json!("前のもの")),
    ] {
        assert_eq!(with(k, v.clone()), (400, "invalid_argument".into()), "{k}: {v}");
    }
    assert_eq!(with("up", json!(format!("shf_{}", "9".repeat(32)))).0, 410);
    let (path, body) = (format!("/api/asks/{}", ask_id(1)), t.body());
    assert_eq!(t.r.phone("PUT", &path, "", &body).status, 401);
    let evil = [("Origin", "https://evil.example"), ("Content-Type", "application/json"), ("Cookie", t.cookie.as_str())];
    assert_eq!(http(t.r.port, "PUT", &path, &evil, body.to_string().as_bytes()).status, 403);
    assert_eq!(http(t.r.port, "POST", "/api/pc/asks/poll", &evil, b"{}").status, 401, "端末は PC の口を使えない");

    // 送り直しは 1 つ。内容が違えば断る。11 件目は断る
    t.ok(1);
    t.ok(1);
    assert_eq!(with("place", json!(0)), (409, "conflict".into()));
    (2..=10).for_each(|n| t.ok(n));
    assert_eq!(t.ask(11, &t.body()), (409, "limit_exceeded".into()));
    assert_eq!((t.list()["asks"].as_array().unwrap().len(), t.drawn()), (10, 0));
    // 絵は、登録した端末だけが見られる
    assert_eq!(t.r.phone("GET", &format!("{path}/picture"), "", &json!({})).status, 401);
    // ほかの端末には、自分のものでないことだけが分かる
    let other = t.r.phone("GET", "/api/shelf", &t.r.pair(), &json!({})).json();
    assert_eq!(other["asks"][0]["mine"], false);
    assert!(other["asks"][0].get("device").is_none() && !other.to_string().contains("dev_"));

    // 前の版の界が出した窓には頼めない
    let key = format!("Bearer {}", t.r.wire.config.lock().unwrap().clone().unwrap().key);
    let h = [("Authorization", key.as_str()), ("Content-Type", "application/json")];
    let old = format!("shf_{}", "7".repeat(32));
    let about = json!({"digest": "0".repeat(64), "size": 1, "cover": 0, "seq": 1, "item": "e".repeat(64),
        "about": {"kind": "world", "project": "作品", "model": "前の窓", "places": ["入口"]}});
    assert_eq!(http(t.r.port, "PUT", &format!("/api/pc/shelf/{old}"), &h, about.to_string().as_bytes()).status, 200);
    assert_eq!(http(t.r.port, "PUT", &format!("/api/pc/shelf/{old}/0"), &h, b"x").status, 200);
    assert_eq!(http(t.r.port, "POST", &format!("/api/pc/shelf/{old}/ready"), &h, b"{}").status, 200);
    let mut b = t.body();
    (b["up"], b["place"]) = (json!(old), json!(0));
    assert_eq!(t.ask(12, &b), (409, "unsupported".into()));
}

/// 預かり先が選択肢の外を渡してきても、PC は描かない。
// Integrity: INV-021
#[test]
fn the_pc_refuses_what_the_relay_should_have_refused() {
    struct Bad(Value, Mutex<Vec<(String, Value)>>);
    impl Link for Bad {
        fn send(&self, _: &str, r: &Request) -> Result<(u16, Vec<u8>)> {
            self.1.lock().unwrap().push((r.path.into(), serde_json::from_slice(r.body).unwrap_or_default()));
            let v = if r.path.ends_with("/poll") { json!({"taken": [self.0], "stopped": [], "waiting": []}) } else { json!({}) };
            Ok((200, v.to_string().into_bytes()))
        }
        fn load(&self) -> Result<Option<Config>> {
            // 前の版の界が書いた設定には、受け取りの項目が無い。初めは入
            let c: Config = serde_json::from_value(json!({"url": "https://kai.test", "key": "0".repeat(64)})).unwrap();
            assert!(c.accept_asks);
            Ok(Some(c))
        }
        fn save(&self, _: Option<&Config>) -> Result<()> {
            unreachable!()
        }
    }
    let t = Stage::new();
    let good = json!({"id": ask_id(1), "up": t.up, "place": 1, "shape": "tall", "quality": "high"});
    for (k, v, why) in [
        ("place", json!(2), "failed"),
        ("shape", json!("huge"), "failed"),
        ("quality", json!("draft"), "failed"),
        ("prompt", json!("rm"), "failed"),
        ("up", json!("../../x"), "missing"),
        ("up", json!(format!("shf_{}", "9".repeat(32))), "missing"),
    ] {
        let mut a = good.clone();
        a[k] = v;
        let link = Arc::new(Bad(a, Mutex::default()));
        let k = kai(&t.r.b, "ui", &t.r.wire).with_renderer(t.painter.clone()).with_link(link.clone());
        k.serve_asks(&[]).unwrap();
        let sent = link.1.lock().unwrap();
        let (path, body) = sent.last().unwrap();
        assert!(path.ends_with("/end") && body["state"] == "failed" && body["reason"] == why, "{path} {body}");
        assert_eq!(body.as_object().unwrap().len(), 3, "理由の文章は送らない");
    }
    // ID がパスの形をしていたら、どこへも送らない
    let mut a = good;
    a["id"] = json!("../state");
    let link = Arc::new(Bad(a, Mutex::default()));
    assert!(t.r.ui.clone().with_link(link.clone()).serve_asks(&[]).is_err());
    assert_eq!((link.1.lock().unwrap().len(), t.drawn(), t.stills().len()), (1, 0, 0));
}

// Integrity: INV-004, INV-021
#[test]
fn two_windows_of_kai_draw_one_picture() {
    let t = Stage::new();
    t.ok(1);
    t.painter.hold.store(true, SeqCst);
    let other = kai(&t.r.b, "ui", &t.r.wire).with_renderer(t.painter.clone()).with_heavy_lock(t.r.b.dir.path().join("heavy"));
    std::thread::scope(|x| {
        for k in [&t.r.ui, &other] {
            x.spawn(move || (0..3).for_each(|_| drop(k.serve_asks(&[]).unwrap())));
        }
    });
    assert_eq!(t.seen(1), s("taken", ""));
    // 違う保存先の界 (別の PC と同じ扱い) は、もう受け取れない
    let far = tempfile::tempdir().unwrap();
    let third = Kai::new(far.path().into(), "ui").with_renderer(t.painter.clone()).with_link(t.r.wire.clone());
    assert_eq!(third.serve_asks(&[]).unwrap(), json!({"news": [], "active": false}));
    t.painter.hold.store(false, SeqCst);
    std::thread::scope(|x| {
        x.spawn(|| t.finish(&other));
        x.spawn(|| t.finish(&t.r.ui));
    });
    assert_eq!((t.seen(1), t.drawn(), t.stills().len()), (s("done", ""), 1, 1));
}

// Integrity: INV-021
#[test]
fn a_pc_leaves_requests_for_windows_it_did_not_show() {
    let t = Stage::new();
    // 同じ預かり先を使う、別の保存先の界。自分の世界も窓に出している
    let far = tempfile::tempdir().unwrap();
    let other = Kai::new(far.path().into(), "ui")
        .with_renderer(t.painter.clone())
        .with_link(t.r.wire.clone())
        .with_heavy_lock(far.path().join("heavy"));
    let store = other.create_project("別の作品").unwrap();
    let world = other.create_world(&store, &Edit::default(), "海").unwrap().world_id;
    other.edit_world(&store, &Edit::default(), &world, &[camera("浜")]).unwrap();
    let seen = other.world(&store, &world).unwrap().0;
    let up = other.send_world(&store, &seen, None).unwrap()["shelf_id"].clone();

    // 先に確かめに来ても、持っていない作品の依頼は受け取らず、失敗にもしない
    t.ok(1);
    assert_eq!(t.finish(&other).len(), 0);
    assert_eq!((t.seen(1), t.drawn()), (s("waiting", ""), 0));
    // 前に待っているものがあっても、自分の分は描ける
    let mut mine = t.body();
    (mine["up"], mine["place"]) = (up, json!(0));
    assert_eq!(t.ask(2, &mine).0, 200);
    t.finish(&other);
    assert_eq!((t.seen(1), t.seen(2)), (s("waiting", ""), s("done", "")));
    // 出した界が来れば、描かれる
    t.finish(&t.r.ui);
    assert_eq!((t.seen(1), t.drawn()), (s("done", ""), 2));
}

// Integrity: INV-021
#[test]
fn a_lost_answer_or_a_crash_never_draws_twice() {
    let t = Stage::new();
    let cut = |ahead: usize| *t.r.wire.fail_at.lock().unwrap() = Some(t.r.wire.sent.lock().unwrap().len() + ahead);
    // 受け取った後、描き始める前に落ちた: 次に確かめたときに 1 枚だけ描く
    t.ok(1);
    let by = {
        t.serve(&t.r.ui);
        let sent = t.r.wire.sent.lock().unwrap();
        let (_, b) = sent.iter().rev().find(|(p, _)| p.ends_with("/take")).unwrap();
        serde_json::from_slice::<Value>(b).unwrap()["by"].clone()
    };
    t.finish(&t.r.ui);
    t.ok(2);
    let key = format!("Bearer {}", t.r.wire.config.lock().unwrap().clone().unwrap().key);
    let h = [("Authorization", key.as_str()), ("Content-Type", "application/json")];
    let body = json!({"by": by}).to_string();
    assert_eq!(http(t.r.port, "POST", &format!("/api/pc/asks/{}/take", ask_id(2)), &h, body.as_bytes()).status, 200);
    t.finish(&t.r.ui);
    assert_eq!((t.seen(2), t.drawn()), (s("done", ""), 2));

    // 絵を送る途中で切れた: 描き直さずに送り直す
    t.ok(3);
    t.serve(&t.r.ui);
    let job = || t.stills().into_iter().find(|j| j.request_id == Some(ask_id(3))).unwrap();
    t.r.ui.wait_job(&t.r.b.store, &job().id, Duration::from_secs(20)).unwrap();
    cut(3);
    assert_eq!(t.r.ui.serve_asks(&[]).unwrap_err().code, "offline");
    assert_eq!(t.seen(3), s("taken", ""));
    *t.r.wire.fail_at.lock().unwrap() = None;
    t.finish(&t.r.ui);
    assert_eq!((t.seen(3), t.drawn()), (s("done", ""), 3));

    // 描いている途中で落ちた: 描き直さず、理由を返す
    t.ok(4);
    t.serve(&t.r.ui);
    let job = t.stills().into_iter().find(|j| j.request_id == Some(ask_id(4))).unwrap();
    t.r.ui.wait_job(&t.r.b.store, &job.id, Duration::from_secs(20)).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    let file = t.r.b.store.path(&format!("jobs/{}/job.json", job.id)).unwrap();
    let mut v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    v["status"] = json!("running");
    std::fs::write(&file, v.to_string()).unwrap();
    t.finish(&t.r.ui);
    assert_eq!((t.seen(4), t.drawn()), (s("failed", "interrupted"), 4));

    // 描いた後で変わった絵は送らない
    t.ok(5);
    t.serve(&t.r.ui);
    let job = t.stills().into_iter().find(|j| j.request_id == Some(ask_id(5))).unwrap();
    let done = t.r.ui.wait_job(&t.r.b.store, &job.id, Duration::from_secs(20)).unwrap();
    std::fs::write(t.r.b.store.path(done.result.unwrap()["path"].as_str().unwrap()).unwrap(), "別の絵").unwrap();
    t.finish(&t.r.ui);
    assert_eq!(t.seen(5), s("failed", "missing"));
}

// Integrity: INV-021
#[test]
fn a_cancelled_request_stays_cancelled_and_can_be_asked_again() {
    let t = Stage::new();
    // 待っている間なら、描かれない
    t.ok(1);
    assert_eq!((t.act("DELETE", 1, ""), t.act("POST", 1, "/cancel")), (409, 200));
    assert_eq!((t.seen(1), t.act("POST", 1, "/cancel")), (s("cancelled", ""), 200));
    t.ok(1);
    t.finish(&t.r.ui);
    assert_eq!((t.seen(1), t.drawn()), (s("cancelled", ""), 0), "送り直しても戻らない");

    // 描いている間なら、すぐ取り消しになり、PC の処理も止まる
    t.painter.hold.store(true, SeqCst);
    t.ok(2);
    t.serve(&t.r.ui);
    while t.drawn() == 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!((t.act("POST", 2, "/cancel"), t.seen(2)), (200, s("cancelled", "")));
    assert_eq!(t.serve(&t.r.ui)["news"][0]["state"], "cancelled");
    t.painter.hold.store(false, SeqCst);
    let job = t.r.ui.wait_job(&t.r.b.store, &t.stills()[0].id, Duration::from_secs(20)).unwrap();
    assert_eq!(job.status, kai_core::job::JobStatus::Cancelled);
    assert_eq!(t.finish(&t.r.ui).len(), 0, "片付けたことは 1 度だけ伝わる");

    // やり直しは新しい依頼。終わったものだけを指せる
    let again = |retry: u32| {
        let mut b = t.body();
        b["retry"] = json!(ask_id(retry));
        b
    };
    assert_eq!(t.ask(3, &again(9)), (409, "conflict".into()));
    assert_eq!(t.ask(3, &again(2)).0, 200);
    assert_eq!(t.ask(4, &again(3)), (409, "conflict".into()), "まだ待っている");
    t.finish(&t.r.ui);
    assert_eq!((t.seen(3), t.seen(2)), (s("done", ""), s("cancelled", "")));
    assert_eq!(t.act("POST", 3, "/cancel"), 409, "できた絵は取り消せない");

    // 送る直前に取り消された絵は、届かない
    t.ok(5);
    t.serve(&t.r.ui);
    let job = t.stills().into_iter().find(|j| j.request_id == Some(ask_id(5))).unwrap();
    t.r.ui.wait_job(&t.r.b.store, &job.id, Duration::from_secs(20)).unwrap();
    assert_eq!(t.act("POST", 5, "/cancel"), 200);
    t.finish(&t.r.ui);
    assert_eq!((t.seen(5), t.act("GET", 5, "/picture")), (s("cancelled", ""), 404));

    // PC の処理の欄で中止しても、取り消しとして伝わる
    t.painter.hold.store(true, SeqCst);
    t.ok(6);
    t.serve(&t.r.ui);
    let job = t.stills().into_iter().find(|j| j.request_id == Some(ask_id(6))).unwrap();
    t.r.b.store.request_cancel(&job.id).unwrap();
    t.painter.hold.store(false, SeqCst);
    t.finish(&t.r.ui);
    assert_eq!(t.seen(6), s("cancelled", ""));
}

// Integrity: INV-021
#[test]
fn a_world_that_changed_since_it_was_shown_is_not_drawn() {
    let mut t = Stage::new();
    t.ok(1);
    t.edit(&[camera("後から")]);
    let news = t.finish(&t.r.ui);
    assert_eq!((t.seen(1), t.drawn()), (s("failed", "changed"), 0));
    // PC には、くわしい理由が残る
    assert_eq!(news.last().unwrap()["error"]["code"], "conflict");
    assert!(t.stills()[0].message.contains("世界が変わった"));
    let e = t.r.ui.retry(&t.r.b.store, &t.stills()[0].id, None).unwrap_err();
    assert_eq!(e.code, "invalid_argument", "やり直すのは、頼んだ人");
    // 出し直せば頼める。前の窓を指す依頼は断る
    let old = t.body();
    t.show();
    assert_eq!(t.ask(2, &old).0, 410);
    t.ok(2);
    t.finish(&t.r.ui);
    assert_eq!((t.seen(2), t.drawn()), (s("done", ""), 1));
}

// Integrity: INV-021
#[test]
fn a_person_at_the_pc_decides_whether_requests_are_taken() {
    let t = Stage::new();
    assert_eq!(t.r.ui.relay_settings().unwrap()["accept_asks"], true, "初めは入");
    t.ok(1);
    assert_eq!(t.r.ai.relay_accept_asks(false).unwrap_err().code, "not_allowed");
    assert_eq!(t.r.ai.serve_asks(&[]).unwrap_err().code, "not_allowed");
    t.r.ui.relay_accept_asks(false).unwrap();
    // 切なら、待っているものも受け取らず、新しいものは預かり先が断る
    assert_eq!(t.finish(&t.r.ui).len(), 0);
    assert_eq!((t.list()["pc"].as_str(), t.seen(1), t.drawn()), (Some("refusing"), s("waiting", ""), 0));
    assert_eq!(t.ask(2, &t.body()), (409, "not_accepting".into()));
    // PC を閉じても、宛先を変えても、切のまま
    t.r.advance(HOUR);
    assert_eq!(t.list()["pc"], "refusing");
    t.r.ui.relay_accept_asks(true).unwrap();
    t.finish(&t.r.ui);
    assert_eq!(t.seen(1), s("done", ""));
    t.r.ui.relay_accept_asks(false).unwrap();
    t.r.ui.relay_setup("https://other.example").unwrap();
    assert_eq!(t.r.ui.relay_settings().unwrap()["accept_asks"], false);
}

// Integrity: INV-021
#[test]
fn a_pc_that_refuses_does_not_stop_the_others() {
    let t = Stage::new();
    // 同じ預かり先を使う別の保存先の界が、受け取りを切にしている
    let (far, wire) = (tempfile::tempdir().unwrap(), Arc::new(Wire::default()));
    *wire.config.lock().unwrap() = t.r.wire.config.lock().unwrap().clone();
    *wire.port.lock().unwrap() = Some(t.r.port);
    let other = Kai::new(far.path().into(), "ui").with_link(wire);
    other.relay_accept_asks(false).unwrap();
    assert_eq!(t.list()["pc"], "refusing", "受け取る PC が 1 台も無い");
    t.serve(&t.r.ui);
    other.serve_asks(&[]).unwrap();
    assert_eq!(t.list()["pc"], "open", "後から切の PC が確かめに来ても");
    t.ok(1);
    t.finish(&t.r.ui);
    assert_eq!(t.seen(1), s("done", ""));
    // 受け取る PC が閉じている間も頼める。全部が切なら断る
    t.r.advance(HOUR);
    other.serve_asks(&[]).unwrap();
    assert_eq!(t.list()["pc"], "closed");
    t.ok(2);
    t.r.ui.relay_accept_asks(false).unwrap();
    assert_eq!((t.list()["pc"].as_str(), t.ask(3, &t.body())), (Some("refusing"), (409, "not_accepting".into())));
    // 使わなくなった PC の「受け取る」は、7 日で忘れる
    t.r.ui.relay_accept_asks(true).unwrap();
    t.r.advance(7 * 24 * HOUR);
    other.serve_asks(&[]).unwrap();
    assert_eq!(t.list()["pc"], "refusing");
}

// Integrity: INV-018, INV-021
#[test]
fn pictures_leave_with_the_window_the_device_or_after_thirty_days() {
    let mut t = Stage::new();
    // 端末の登録を外すと、終わっていない依頼は描かれない
    let lost = t.r.pair();
    assert_eq!(t.r.phone("PUT", &format!("/api/asks/{}", ask_id(1)), &lost, &t.body()).status, 200);
    assert_eq!(t.r.phone("DELETE", "/api/device", &lost, &json!({})).status, 200);
    assert_eq!(t.seen(1), s("cancelled", ""));

    // 30 日で、誰も開かなくても消える
    t.ok(2);
    t.finish(&t.r.ui);
    assert_eq!(t.r.advance(29 * 24 * HOUR)["objects"], 4, "窓・表紙・絵 (2 つに分けて置く)");
    assert_eq!(t.r.advance(24 * HOUR + 1000)["objects"], 2);
    assert_eq!(t.list()["asks"], json!([]));

    // 窓を外すと、待っている依頼も、できた絵も消える。消せなければ、消えるまでやり直す
    t.ok(3);
    t.finish(&t.r.ui);
    t.ok(4);
    http(t.r.port, "POST", "/__test/r2?fail=1", &[], b"");
    assert_eq!(t.r.phone("DELETE", &format!("/api/shelf/{}", t.up), &t.cookie, &json!({})).status, 200);
    assert_eq!((t.list()["asks"].clone(), t.act("GET", 3, "/picture")), (json!([]), 404));
    assert_eq!(t.r.advance(0)["objects"], 4);
    http(t.r.port, "POST", "/__test/r2?fail=0", &[], b"");
    assert_eq!(t.r.advance(601_000)["objects"], 0);
    let before = t.drawn();
    t.finish(&t.r.ui);
    assert_eq!(t.drawn(), before);

    // 新しい姿に替えただけなら、前の絵は残る
    t.edit(&[camera("三つ目")]);
    t.show();
    t.ok(5);
    t.finish(&t.r.ui);
    t.edit(&[camera("四つ目")]);
    t.show();
    assert_eq!((t.seen(5), t.act("GET", 5, "/picture")), (s("done", ""), 200));
}

// Integrity: INV-021, INV-022
#[test]
fn a_movie_and_a_request_from_the_phone_wait_for_each_other_and_stop_alone() {
    let t = Stage::new();
    let store = &t.r.b.store;
    // この PC の Blender の有無で結果が変わらないようにする
    let _ = t.r.ui.clone().with_blender(Err(kai_core::KaiError::new("disabled", "使わない")));
    let film = || {
        let ask = json!({"world_id": t.world, "end": 0.5, "fps": 24, "width": 64, "height": 64});
        let p: MovieParams = serde_json::from_value(ask).unwrap();
        t.r.ui.export_movie(store, p, Default::default()).unwrap().id
    };
    let until = |what: &str, f: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(20);
        while !f() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let done = |id: &str| t.r.ui.wait_job(store, id, Duration::from_secs(20)).unwrap();
    let frames = |id: &str| store.root().join("jobs").join(id).join("frames");

    // 動画を描いている間に届いた依頼は、受け取るが、順番を待つ
    t.painter.roll.store(true, SeqCst);
    let movie = film();
    until("動画が始まらない", &|| *t.painter.filmed.lock().unwrap() == 11);
    t.ok(1);
    t.serve(&t.r.ui);
    std::thread::sleep(Duration::from_millis(400));
    t.serve(&t.r.ui);
    assert_eq!((t.seen(1), t.drawn(), t.stills()[0].status), (s("taken", ""), 0, JobStatus::Queued));
    // 待っている依頼の取り消しは、動画を止めない
    assert_eq!(t.act("POST", 1, "/cancel"), 200);
    t.finish(&t.r.ui);
    assert_eq!((done(&t.stills()[0].id).status, store.job(&movie).unwrap().status), (JobStatus::Cancelled, JobStatus::Running));
    assert_eq!(std::fs::read_dir(frames(&movie)).unwrap().count(), 11, "描きかけの絵に触らない");
    // 動画の中止は、次の依頼を止めない
    t.ok(2);
    t.serve(&t.r.ui);
    store.request_cancel(&movie).unwrap();
    assert_eq!(done(&movie).status, JobStatus::Cancelled);
    let news = t.finish(&t.r.ui);
    assert_eq!((t.seen(2), t.drawn(), frames(&movie).exists()), (s("done", ""), 1, false), "{news:?}");
    t.painter.roll.store(false, SeqCst);

    // 依頼を描いている間は、動画が待つ。依頼を取り消しても、動画は最後まで出来る
    t.painter.hold.store(true, SeqCst);
    t.ok(3);
    t.serve(&t.r.ui);
    until("依頼を描き始めない", &|| t.drawn() == 2);
    let movie = film();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!((store.job(&movie).unwrap().status, *t.painter.filmed.lock().unwrap()), (JobStatus::Queued, 11));
    assert_eq!(t.act("POST", 3, "/cancel"), 200);
    t.serve(&t.r.ui);
    t.painter.hold.store(false, SeqCst);
    let m = done(&movie);
    assert_eq!((m.status, t.seen(3)), (JobStatus::Succeeded, s("cancelled", "")), "{m:?}");
    assert!(store.root().join(m.result.unwrap()["path"].as_str().unwrap()).is_file());
}

// Integrity: INV-018, INV-021
#[test]
fn recovered_world_is_never_published_or_drawn_for_a_phone() {
    let t = Stage::new();
    let store = &t.r.b.store;
    let at = t.r.ui.world(store, &t.world).unwrap().0;
    std::fs::write(store.root().join(format!("worlds/{}/{:06}.json", t.world, at.head.seq)), b"{").unwrap();
    let sent = t.r.wire.sent.lock().unwrap().len();
    assert_eq!(t.r.ui.send_world(store, &at, None).unwrap_err().code, "corrupt");
    assert_eq!(t.r.wire.sent.lock().unwrap().len(), sent);
    t.ok(1);
    let news = t.finish(&t.r.ui);
    assert_eq!(news.last().unwrap()["error"]["code"], "corrupt");
    assert_eq!(t.seen(1).0, "failed");
    assert_eq!(t.drawn(), 0);
}

// Integrity: INV-018, INV-021
#[test]
fn a_reused_generation_or_unpinned_window_cannot_authorize_a_different_picture() {
    let mut t = Stage::new();
    t.edit(&[camera("第三の位置")]);
    t.show();
    let store = &t.r.b.store;
    let ui = &t.r.ui;
    let at = ui.world(store, &t.world).unwrap().0;
    let original = store.window(&t.up).unwrap().unwrap();
    assert_eq!(original.head.as_ref(), Some(&at.head));
    let local = store.root().join(format!("windows/{}.json", t.up));
    let bytes = std::fs::read(&local).unwrap();
    // 作品の控えから編集すると、公開した世界と同じ世代番号に戻る。
    std::fs::write(store.root().join("project.json"), b"{").unwrap();
    t.edit(&[camera("別の位置")]);
    let (now, _, warnings) = ui.world(store, &t.world).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(now.generation, at.generation);
    assert_ne!(now.head, at.head);
    assert_eq!(ui.send_world(store, &at, None).unwrap_err().code, "conflict");
    t.ok(1);
    t.finish(ui);
    assert_eq!((t.seen(1), t.drawn()), (s("failed", "changed"), 0));
    assert_eq!(std::fs::read(&local).unwrap(), bytes);

    // 旧記録に現在の head を暗黙に補わない。
    let mut legacy = serde_json::to_value(original).unwrap();
    legacy["version"] = json!(1);
    legacy.as_object_mut().unwrap().remove("head");
    std::fs::write(&local, serde_json::to_vec(&legacy).unwrap()).unwrap();
    assert!(store.window(&t.up).unwrap().unwrap().head.is_none());
    t.ok(2);
    t.finish(ui);
    assert_eq!((t.seen(2), t.drawn()), (s("failed", "changed"), 0));
}
