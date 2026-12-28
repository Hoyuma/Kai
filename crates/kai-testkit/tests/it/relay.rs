//! 本物の Worker のコード (cloud/worker.mjs) を Node で動かし、界の本物の Service と往復させる。
//! Cloudflare にも、この PC の外にも通信しない。

use crate::review::NoGpu;
use crate::{Bench, bench};
use kai_core::geom::{Material, Primitive, Transform};
use kai_core::model::Recipe;
use kai_core::relay::{Config, Link, Request};
use kai_core::service::{About, Created, JobOptions, ReviewParams};
use kai_core::{Edit, Kai, KaiError, Result, tools};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

const HOST: &str = "kai.test";
const URL: &str = "https://kai.test";
pub const HOUR: u64 = 3_600_000;

pub struct Answer {
    pub status: u16,
    head: String,
    pub body: Vec<u8>,
}
impl Answer {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v))
    }
}

pub fn http(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Answer {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut head = format!("{method} {path} HTTP/1.0\r\nHost: {HOST}\r\nContent-Length: {}\r\n", body.len());
    headers.iter().for_each(|(k, v)| head += &format!("{k}: {v}\r\n"));
    s.write_all(format!("{head}\r\n").as_bytes()).unwrap();
    // 途中で断られたら、残りは送れなくてよい
    let sent = s.write_all(body);
    let mut all = Vec::new();
    let received = s.read_to_end(&mut all);
    let at = all
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or_else(|| panic!("{method}: 応答ヘッダーなし (送信 {sent:?}、受信 {received:?})"));
    let head = String::from_utf8_lossy(&all[..at]).into_owned();
    Answer { status: head.split(' ').nth(1).unwrap().parse().unwrap(), head, body: all[at + 4..].to_vec() }
}

/// 界から見た通信。宛先の名前を確かめてから、手元の Worker へつなぐ。
#[derive(Default)]
pub struct Wire {
    pub config: Mutex<Option<Config>>,
    pub port: Mutex<Option<u16>>,
    /// (方法とパス, 本文)
    pub sent: Mutex<Vec<(String, Vec<u8>)>>,
    pub fail_at: Mutex<Option<usize>>,
}
impl Link for Wire {
    fn send(&self, host: &str, r: &Request) -> Result<(u16, Vec<u8>)> {
        assert_eq!(host, HOST);
        let mut sent = self.sent.lock().unwrap();
        sent.push((format!("{} {}", r.method, r.path), r.body.to_vec()));
        let port = self.port.lock().unwrap().filter(|_| *self.fail_at.lock().unwrap() != Some(sent.len()));
        let port = port.ok_or_else(|| KaiError::new("offline", "試験用の切断"))?;
        let a = http(port, r.method, r.path, &[("Authorization", &format!("Bearer {}", r.key)), ("Content-Type", r.content_type)], r.body);
        Ok((a.status, a.body))
    }
    fn load(&self) -> Result<Option<Config>> {
        Ok(self.config.lock().unwrap().clone())
    }
    fn save(&self, c: Option<&Config>) -> Result<()> {
        *self.config.lock().unwrap() = c.cloned();
        Ok(())
    }
}

pub struct Rig {
    pub b: Bench,
    pub made: Created,
    /// 人が使う画面と、AI が使う MCP
    pub ui: Kai,
    pub ai: Kai,
    pub wire: Arc<Wire>,
    pub node: Child,
    pub port: u16,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = self.node.kill();
        let _ = self.node.wait();
    }
}

pub fn kai(b: &Bench, origin: &'static str, wire: &Arc<Wire>) -> Kai {
    Kai::new(b.kai.workspace.clone(), origin).with_renderer(Arc::new(NoGpu)).with_link(wire.clone())
}

/// 本物の Worker を手元で動かす。`db` を渡すと、その中身を引き継ぐ。
pub fn start(hash: &str, db: Option<&Path>, r2: bool) -> (Child, u16) {
    let mut c = Command::new("node");
    c.arg("--no-warnings").arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cloud/local.mjs")).args([hash, "0"]);
    if let Some(p) = db {
        c.arg(p);
    }
    if !r2 {
        c.env("KAI_NO_R2", "1");
    }
    let mut node = c.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("Worker の試験には Node.js 22.13 以上が要ります");
    let mut line = String::new();
    BufReader::new(node.stdout.take().unwrap()).read_line(&mut line).unwrap();
    (node, line.trim().parse().unwrap())
}

pub fn rig() -> Rig {
    let b = bench();
    let r = Recipe { primitive: Primitive::Box { size: [2.0, 1.0, 1.0] }, material: Material::default() };
    let about = About { note: "最初の形".into(), prompt: Some("ひみつの依頼文".into()) };
    let made = b.kai.create_primitive(&b.store, &Edit::default(), "箱", r, Transform::default(), about).unwrap();
    let wire = Arc::new(Wire::default());
    let (ui, ai) = (kai(&b, "ui", &wire), kai(&b, "mcp", &wire));
    let hash = ui.relay_setup(URL).unwrap()["key_hash"].as_str().unwrap().to_string();
    let (node, port) = start(&hash, None, true);
    *wire.port.lock().unwrap() = Some(port);
    Rig { b, made, ui, ai, wire, node, port }
}

impl Rig {
    fn export(&self) -> String {
        let p: ReviewParams = serde_json::from_value(json!({"revision_ids": [self.made.revision_id], "frames": 0})).unwrap();
        self.ui.export_review(&self.b.store, p, JobOptions::default()).unwrap().id
    }
    fn share(&self, job: &str) -> Value {
        self.ui.share_review(&self.b.store, job, 7, None).unwrap()
    }
    pub fn phone(&self, method: &str, path: &str, cookie: &str, body: &Value) -> Answer {
        let h = [("Origin", "http://kai.test"), ("Content-Type", "application/json"), ("Cookie", cookie)];
        http(self.port, method, path, &h, if method == "GET" { b"".to_vec() } else { body.to_string().into_bytes() }.as_slice())
    }
    fn try_code(&self, code: &str) -> Answer {
        self.phone("POST", "/api/pair", "", &json!({"code": code, "name": "iPhone"}))
    }
    /// 端末を登録して Cookie を返す。
    pub fn pair(&self) -> String {
        let a = self.try_code(&self.ui.relay_code().unwrap());
        assert_eq!(a.status, 200, "{}", a.text());
        a.header("set-cookie").unwrap().split(';').next().unwrap().to_string()
    }
    pub fn advance(&self, ms: u64) -> Value {
        http(self.port, "POST", &format!("/__test/advance?ms={ms}"), &[], b"").json()
    }
    pub fn reply(&self) -> Value {
        let rev = self.b.store.revision(&self.made.revision_id).unwrap();
        let print = kai_core::review::fingerprint(&self.b.store.load_model(&rev).unwrap());
        json!({"format": "kai.review", "version": 1, "revision_id": rev.id, "fingerprint": print, "verdict": "revise",
            "comments": [{"text": "角を丸く", "position": [1.0, 0.5, 0.5]}], "created_at": "2026-12-28T00:00:00.000Z"})
    }
    fn path(share: &Value) -> String {
        share["url"].as_str().unwrap().strip_prefix(URL).unwrap().to_string()
    }
}

// Integrity: INV-003, INV-004, INV-009
#[test]
fn a_review_reaches_the_phone_and_the_reply_comes_back_once() {
    let r = rig();
    let share = r.share(&r.export());
    let path = Rig::path(&share);
    let cookie = r.pair();
    let page = r.phone("GET", &path, &cookie, &json!({}));
    assert_eq!(page.status, 200);
    // 書き出しと同じ画面に、同じ宛先へ返事を送る部分だけが足される
    let html = page.text();
    assert!(
        html.contains("connect-src 'self'; base-uri 'none'") && html.contains("location.pathname+\"/reply\"") && html.contains("最初の形")
    );
    assert!(r.phone("GET", "/", &cookie, &json!({})).text().contains("試作 r1"));

    // PC が止まっている間に、同じ返事が 2 度送られても 1 件
    for _ in 0..2 {
        assert_eq!(r.phone("POST", &format!("{path}/reply"), &cookie, &r.reply()).status, 200);
    }
    let before = r.b.store.load().unwrap();
    let got = tools::call(&r.ai, "review_receive", json!({})).unwrap().value;
    assert_eq!((got["received"].as_array().unwrap().len(), got["received"][0]["project"].as_str()), (1, Some("試作")), "{got}");
    assert_eq!(r.b.store.reviews().unwrap()[0].reply.comments[0].text, "角を丸く");
    assert_eq!(r.ui.receive_replies(&[]).unwrap(), json!({"received": [], "waiting": []}));
    // 受け取った後に同じ返事が届いても、記録は増えない
    r.phone("POST", &format!("{path}/reply"), &cookie, &r.reply());
    r.ui.receive_replies(&[]).unwrap();
    assert_eq!(r.b.store.reviews().unwrap().len(), 1);
    let after = r.b.store.load().unwrap();
    assert_eq!((after.state, after.project.generation), (before.state, before.project.generation));
}

// Integrity: INV-010
#[test]
fn nothing_is_sent_until_a_person_sets_the_destination_and_allows_the_ai() {
    let r = rig();
    let job = r.export();
    let ask = |k: &Kai| tools::call(k, "review_share", json!({"project": "試作", "job_id": job})).map(|o| o.value).map_err(|e| e.code);
    // 許可が切なら、MCP も CLI も送れない
    for origin in ["mcp", "cli"] {
        assert_eq!(ask(&kai(&r.b, origin, &r.wire)).unwrap_err(), "not_allowed");
    }
    // 宛先・許可・端末は、画面からしか変えられない
    let code = |x: Result<()>| x.unwrap_err().code;
    assert_eq!(code(r.ai.relay_setup("https://evil.example").map(drop)), "not_allowed");
    assert_eq!(code(r.ai.relay_allow_ai(true)), "not_allowed");
    assert_eq!(code(r.ai.relay_code().map(drop)), "not_allowed");
    assert_eq!(code(r.ai.remove_device("dev_x")), "not_allowed");
    assert_eq!(code(r.ai.relay_forget()), "not_allowed");
    assert!(r.wire.sent.lock().unwrap().is_empty());

    r.ui.relay_allow_ai(true).unwrap();
    assert!(ask(&r.ai).unwrap()["url"].as_str().unwrap().starts_with("https://kai.test/r/shr_"));

    // 設定を消したら、何も送らない。通信を渡していない界は、もともと送れない
    r.ui.relay_forget().unwrap();
    r.wire.sent.lock().unwrap().clear();
    assert_eq!(ask(&r.ai).unwrap_err(), "not_configured");
    assert_eq!(r.ui.receive_replies(&[]).unwrap_err().code, "not_configured");
    assert_eq!(ask(&r.b.kai).unwrap_err(), "unsupported");
    assert!(r.wire.sent.lock().unwrap().is_empty());
}

// Integrity: INV-010
#[test]
fn only_the_exported_page_leaves_and_secrets_stay_home() {
    let r = rig();
    let job = r.export();
    r.ui.relay_allow_ai(true).unwrap();
    let share = tools::call(&r.ai, "review_share", json!({"project": "試作", "job_id": job})).unwrap().value;
    let state = tools::call(&r.ai, "review_shares", json!({})).unwrap().value;
    let sent = r.wire.sent.lock().unwrap().iter().fold(String::new(), |a, (p, b)| a + p + &String::from_utf8_lossy(b));
    let root = r.b.store.root().to_string_lossy().into_owned();
    for secret in ["ひみつの依頼文", &root, &job] {
        assert!(!sent.contains(secret), "{secret}");
    }
    let key = r.wire.config.lock().unwrap().clone().unwrap().key;
    assert!(!sent.contains(&key) && !format!("{share}{state}").contains(&key));
    let mut dirs = vec![r.b.dir.path().to_path_buf()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() {
                dirs.push(e.path());
            } else {
                assert!(!String::from_utf8_lossy(&std::fs::read(e.path()).unwrap_or_default()).contains(&key), "{:?}", e.path());
            }
        }
    }
    // 宛先を変えたら、前の鍵を新しい相手に見せない
    r.ui.relay_setup("https://other.example").unwrap();
    let c = r.wire.config.lock().unwrap().clone().unwrap();
    assert!(c.key != key && !c.allow_ai);

    // 書き出した後で変わったファイルと、書き出し以外のジョブは送らない
    let path = r.b.store.job(&job).unwrap().result.unwrap()["path"].as_str().unwrap().to_string();
    std::fs::write(r.b.store.path(&path).unwrap(), "別の中身").unwrap();
    r.wire.sent.lock().unwrap().clear();
    assert_eq!(r.ui.share_review(&r.b.store, &job, 7, None).unwrap_err().code, "conflict");
    assert!(r.wire.sent.lock().unwrap().is_empty());
}

// Integrity: INV-004
#[test]
fn an_interrupted_or_repeated_upload_ends_as_one_review() {
    let r = rig();
    let job = r.export();
    let cookie = r.pair();
    // 最初の部分を送るところで切れる
    *r.wire.fail_at.lock().unwrap() = Some(r.wire.sent.lock().unwrap().len() + 2);
    assert_eq!(r.ui.share_review(&r.b.store, &job, 7, Some("a")).unwrap_err().code, "offline");
    assert!(r.phone("GET", "/", &cookie, &json!({})).text().contains("いまはありません"), "途中のものは見せない");
    *r.wire.fail_at.lock().unwrap() = None;
    let one = r.ui.share_review(&r.b.store, &job, 7, Some("a")).unwrap();
    let n = r.wire.sent.lock().unwrap().len();
    assert_eq!(r.ui.share_review(&r.b.store, &job, 7, Some("a")).unwrap(), one);
    assert_eq!(r.wire.sent.lock().unwrap().len(), n + 1, "2 度目は中身を送り直さない");
    assert_eq!(r.ui.relay_state().unwrap()["shares"].as_array().unwrap().len(), 1);
}

// Integrity: INV-010
#[test]
fn strangers_revoked_and_expired_reviews_are_refused() {
    let r = rig();
    let job = r.export();
    let (share, cookie) = (r.share(&job), r.pair());
    let path = Rig::path(&share);
    let get = |c: &str, p: &str| r.phone("GET", p, c, &json!({}));

    // ホーム画面のアイコンは、iOS が Cookie なしで取りに来ても渡す
    assert!(get("", "/").text().contains(r#"<link rel="apple-touch-icon" href="/icon.png">"#));
    assert!(get("", "/").text().contains(r#"name="apple-mobile-web-app-title" content="界 - Kai -""#));
    let icon = get("", "/icon.png");
    assert_eq!((icon.status, icon.header("content-type")), (200, Some("image/png")));
    assert!(icon.body.starts_with(b"\x89PNG"));

    // 未登録の相手には、ある版も無い版も同じ答え
    let (a, b) = (get("", &path), get("", &format!("/r/shr_{}", "0".repeat(32))));
    assert_eq!((a.status, a.text()), (401, b.text()));
    assert_eq!(get(&format!("__Host-kai={}", "0".repeat(64)), &path).status, 401);
    assert_eq!(r.phone("POST", &format!("{path}/reply"), "", &r.reply()).status, 401);
    // 端末の Cookie では PC の口を使えず、違う鍵も断る
    assert_eq!(get(&cookie, "/api/pc/state").status, 401);
    assert_eq!(http(r.port, "GET", "/api/pc/state", &[("Authorization", &format!("Bearer {}", "0".repeat(64)))], b"").status, 401);
    // ほかのサイトからの要求は、登録済みでも断る
    let h = [("Origin", "https://evil.example"), ("Content-Type", "application/json"), ("Cookie", cookie.as_str())];
    assert_eq!(http(r.port, "POST", &format!("{path}/reply"), &h, r.reply().to_string().as_bytes()).status, 403);

    let ok = get(&cookie, &path);
    for (k, v) in [("cache-control", "no-store"), ("x-robots-tag", "noindex"), ("content-security-policy", "default-src 'none'")] {
        assert!(ok.header(k).is_some_and(|x| x.contains(v)), "{k}");
    }

    // 取り消すとすぐ見られず、返事も送れず、同じ依頼では復活しない
    r.ai.revoke_share(share["share_id"].as_str().unwrap()).unwrap();
    assert_eq!((get(&cookie, &path).status, r.advance(0)["chunks"].as_u64()), (404, Some(0)));
    assert_eq!(r.phone("POST", &format!("{path}/reply"), &cookie, &r.reply()).status, 410);
    assert_eq!(r.ui.share_review(&r.b.store, &job, 7, None).unwrap_err().code, "gone");

    // 期限が来たら、誰も開かなくても中身が消える
    let second = r.ui.share_review(&r.b.store, &job, 1, Some("もう一度")).unwrap();
    assert!(r.advance(23 * HOUR)["chunks"].as_u64() > Some(0));
    assert_eq!(get(&cookie, &Rig::path(&second)).status, 200);
    assert_eq!(r.advance(HOUR + 1000)["chunks"], 0);
    assert_eq!(get(&cookie, &Rig::path(&second)).status, 404);

    // 取り消したものは、元の期限を過ぎてから同じ依頼を送り直しても復活しない
    r.advance(8 * 24 * HOUR);
    assert_eq!(r.ui.share_review(&r.b.store, &job, 7, None).unwrap_err().code, "gone");
    assert_eq!(get(&cookie, &path).status, 404);
    assert_eq!(r.ui.relay_state().unwrap()["shares"], json!([]), "取り消しの記録は一覧に残さない");
}

#[test]
fn comments_added_while_a_reply_is_on_its_way_are_kept() {
    let html = include_str!("../../../kai-core/assets/review.html");
    let line = html.lines().find(|l| l.starts_with("const settle=")).expect("送れた分だけを片付ける処理");
    let script = format!(
        r#"{line}
        const a={{text:"a"}},b={{text:"b"}},same={{notes:[a],verdict:"hold"}},more={{notes:[a,b],verdict:"accept"}};
        settle(same,[a],"hold");settle(more,[a],"hold");console.log(JSON.stringify([same,more]))"#
    );
    let out = Command::new("node").args(["-e", &script]).output().unwrap();
    let got: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(got, json!([{"notes": [], "verdict": null}, {"notes": [{"text": "b"}], "verdict": "accept"}]));
}

// Integrity: INV-010
#[test]
fn a_code_works_once_for_ten_minutes_and_dies_after_wrong_guesses() {
    let r = rig();
    let code = r.ui.relay_code().unwrap();
    let a = r.try_code(&format!("{}-{}", code[..4].to_lowercase(), &code[4..]));
    let cookie = a.header("set-cookie").unwrap().to_string();
    for part in ["__Host-kai=", "HttpOnly", "Secure", "SameSite=Lax", "Path=/"] {
        assert!(cookie.contains(part), "{part}");
    }
    assert_eq!(r.try_code(&code).status, 403, "2 度は使えない");

    let code = r.ui.relay_code().unwrap();
    r.advance(10 * 60_000 + 1000);
    assert_eq!(r.try_code(&code).status, 403, "期限切れ");

    let old = r.ui.relay_code().unwrap();
    let code = r.ui.relay_code().unwrap();
    assert_eq!(r.try_code(&old).status, 403, "新しいコードを出すと、前のものは使えない");
    for _ in 0..9 {
        assert_eq!(r.try_code("00000000").status, 403);
    }
    assert_eq!(r.try_code(&code).status, 403, "間違いが続くと、正しいコードも使えない");

    // 端末を外すと、すぐ見られなくなる
    let c = cookie.split(';').next().unwrap();
    assert_eq!(r.phone("GET", "/", c, &json!({})).status, 200);
    let id = r.ui.relay_state().unwrap()["devices"][0]["device_id"].as_str().unwrap().to_string();
    r.ui.remove_device(&id).unwrap();
    assert_eq!(r.phone("GET", "/", c, &json!({})).status, 401);
}

#[test]
fn a_reply_reaches_a_project_opened_from_another_folder() {
    let r = rig();
    // 保存先の外へ移した作品を、画面で開いて送る
    let outside = r.b.dir.path().join("ほかの場所");
    std::fs::rename(r.b.store.root(), &outside).unwrap();
    let store = kai_core::Store::open(&outside).unwrap();
    let p: ReviewParams = serde_json::from_value(json!({"revision_ids": [r.made.revision_id], "frames": 0})).unwrap();
    let job = r.ui.export_review(&store, p, JobOptions::default()).unwrap().id;
    let share = r.ui.share_review(&store, &job, 7, None).unwrap();
    let print = kai_core::review::fingerprint(&store.load_model(&store.revision(&r.made.revision_id).unwrap()).unwrap());
    let reply = json!({"format": "kai.review", "version": 1, "revision_id": r.made.revision_id, "fingerprint": print, "verdict": "hold",
        "comments": [], "created_at": "2026-12-28T00:00:00.000Z"});
    assert_eq!(r.phone("POST", &format!("{}/reply", Rig::path(&share)), &r.pair(), &reply).status, 200);
    // 開いていない間は、理由を付けて預かったまま。開いていれば届く
    assert_eq!(r.ai.receive_replies(&[]).unwrap()["waiting"][0]["error"]["code"], "not_found");
    let got = r.ui.receive_replies(std::slice::from_ref(&store)).unwrap();
    assert_eq!((got["received"].as_array().unwrap().len(), got["waiting"].as_array().unwrap().len()), (1, 0), "{got}");
    assert_eq!(store.reviews().unwrap().len(), 1);
}

// Integrity: INV-003
#[test]
fn a_reply_that_does_not_match_is_kept_waiting_with_a_reason() {
    let r = rig();
    let path = Rig::path(&r.share(&r.export()));
    let cookie = r.pair();
    let send = |k: &str, v: Value| {
        let mut x = r.reply();
        x[k] = v;
        r.phone("POST", &format!("{path}/reply"), &cookie, &x).status
    };
    assert_eq!(send("format", json!("other")), 400);
    assert_eq!(send("comments", json!("x".repeat(300_000))), 400, "大きすぎる返事");
    assert_eq!(send("fingerprint", json!("0".repeat(64))), 200);
    assert_eq!(send("revision_id", json!(format!("rev_{}", "a".repeat(32)))), 200);
    // 受け取れないものがあっても、後ろの正しい返事は届く
    assert_eq!(send("verdict", json!("accept")), 200);
    let got = r.ui.receive_replies(&[]).unwrap();
    let codes: Vec<&str> = got["waiting"].as_array().unwrap().iter().map(|w| w["error"]["code"].as_str().unwrap()).collect();
    assert_eq!((codes, got["received"].as_array().unwrap().len()), (vec!["conflict", "not_found"], 1), "{got}");
    assert_eq!(r.ui.relay_state().unwrap()["waiting_replies"], 2);
    assert_eq!(r.b.store.reviews().unwrap().len(), 1);
}

// Integrity: INV-016
#[test]
fn a_reply_reaches_a_work_that_was_taken_over() {
    let r = rig();
    let share = r.share(&r.export());
    let print = kai_core::review::fingerprint(&r.b.store.load_model(&r.b.store.revision(&r.made.revision_id).unwrap()).unwrap());
    let reply = json!({"format": "kai.review", "version": 1, "revision_id": r.made.revision_id, "fingerprint": print, "verdict": "accept",
        "comments": [], "created_at": "2026-12-28T00:00:00.000Z"});
    assert_eq!(r.phone("POST", &format!("{}/reply", Rig::path(&share)), &r.pair(), &reply).status, 200);

    // 宛先と鍵は置き場と別にあるので、置き場が変わっても同じものを使う
    let new = Kai::new(r.b.dir.path().join("Works"), "ui").with_renderer(Arc::new(NoGpu)).with_link(r.wire.clone());
    let done = new.take_over(&r.b.kai.workspace, true, &|_, _| Ok(())).unwrap();
    assert!(done.iter().all(|c| c.error.is_none()), "{done:?}");
    let got = new.receive_replies(&[]).unwrap();
    assert_eq!((got["received"].as_array().unwrap().len(), got["waiting"].as_array().unwrap().len()), (1, 0), "{got}");
    assert_eq!(new.open_project("試作").unwrap().reviews().unwrap().len(), 1);
}

#[test]
fn early_rejection_survives_the_request_body_arriving_later() {
    let r = rig();
    let mut s = TcpStream::connect(("127.0.0.1", r.port)).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    s.write_all(b"POST /api/asks/example/cancel HTTP/1.0\r\nHost: kai.test\r\nContent-Length: 2\r\n\r\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(80));
    s.write_all(b"{}").unwrap();
    let mut response = String::new();
    s.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 403 ") && response.contains("\r\n\r\n"), "{response}");
}
