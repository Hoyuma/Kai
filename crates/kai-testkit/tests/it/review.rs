use crate::{Bench, bench};
use kai_core::geom::{Material, Primitive, Transform};
use kai_core::model::Recipe;
use kai_core::service::{About, Created, JobOptions, ReviewParams};
use kai_core::{Edit, PreviewRenderer, PreviewRequest, Result};
use serde_json::{Value, json};
use std::sync::Arc;

pub struct NoGpu;
impl PreviewRenderer for NoGpu {
    fn render_world(&self, _: &kai_core::world::WorldRequest) -> kai_core::Result<kai_core::world::WorldImage> {
        unreachable!()
    }
    fn render(&self, _: &PreviewRequest) -> Result<Vec<u8>> {
        Ok(vec![])
    }
    fn shader(&self) -> &'static str {
        "// </script> シェーダー"
    }
}

fn setup() -> (Bench, Created) {
    let mut b = bench();
    b.kai = b.kai.with_renderer(Arc::new(NoGpu));
    let r = Recipe { primitive: Primitive::Box { size: [2.0, 1.0, 1.0] }, material: Material::default() };
    let about = About { note: "</script><img src=x onerror=alert(1)>".into(), prompt: Some("ひみつの依頼文".into()) };
    let c = b.kai.create_primitive(&b.store, &Edit::default(), "箱", r, Transform::default(), about).unwrap();
    (b, c)
}

fn page(b: &Bench, c: &Created) -> (Value, String) {
    let p: ReviewParams = serde_json::from_value(json!({"revision_ids": [c.revision_id], "frames": 0})).unwrap();
    let v = b.kai.export_review(&b.store, p, JobOptions::default()).unwrap().result.unwrap();
    let text = std::fs::read_to_string(b.store.root().join(v["path"].as_str().unwrap())).unwrap();
    (v, text)
}

fn data(html: &str) -> Value {
    let a = html.split("id=\"data\">").nth(1).unwrap().split("</script>").next().unwrap();
    serde_json::from_str(a).unwrap()
}

// Integrity: INV-010, INV-011
#[test]
fn the_review_page_is_self_contained_and_leaves_out_private_data() {
    let (b, c) = setup();
    let (_, html) = page(&b, &c);
    assert!(html.contains("default-src 'none'") && !html.contains("connect-src"));
    // 外を指す参照と、通信の API が無い
    for bad in
        ["http://", "https://", "fetch(", "XMLHttpRequest", "WebSocket", "sendBeacon", "import(", "ひみつの依頼文", "Temp", "KAI_DATA"]
    {
        assert!(!html.contains(bad), "{bad}");
    }
    // 作品の文字がタグとして解釈されない。script は data・shader・本体の 3 つだけ
    assert!(!html.contains("<img src=x"));
    assert_eq!((html.matches("<script").count(), html.matches("</script>").count()), (3, 3));
    let d = data(&html);
    assert_eq!(d["revisions"][0]["note"], "</script><img src=x onerror=alert(1)>");
    assert_eq!(d["revisions"][0]["size"], json!([2.0, 1.0, 1.0]));
    let keys: Vec<&String> = d["revisions"][0].as_object().unwrap().keys().collect();
    for k in ["prompt", "params", "job_id", "files", "provenance"] {
        assert!(!keys.iter().any(|x| *x == k), "{k}");
    }
}

// Integrity: INV-003, INV-004
#[test]
fn a_reply_is_kept_once_and_never_changes_the_project() {
    let (b, c) = setup();
    let print = data(&page(&b, &c).1)["revisions"][0]["fingerprint"].clone();
    let reply = json!({"format": "kai.review", "version": 1, "revision_id": c.revision_id, "fingerprint": print, "verdict": "revise",
        "comments": [{"text": "角を丸く", "position": [1.0, 0.5, 0.5], "view": {"yaw": 0.6, "pitch": 0.4, "distance": 4.0, "target": [0, 0, 0]}}, {"text": "全体は良い"}],
        "created_at": "2026-12-28T00:00:00.000Z"});
    let before = b.store.load().unwrap();
    // 会話に貼られた前後の文は読み飛ばす
    let r = b.kai.import_review(&b.store, &format!("見たよ！\n{reply}\nよろしく")).unwrap();
    assert_eq!(b.kai.import_review(&b.store, &reply.to_string()).unwrap().id, r.id);
    assert_eq!(b.store.reviews().unwrap(), std::slice::from_ref(&r));
    assert_eq!(r.reply.comments[0].position, Some([1.0, 0.5, 0.5]));
    let after = b.store.load().unwrap();
    assert_eq!((after.state, after.project.generation), (before.state, before.project.generation));

    let change = |k: &str, v: Value| {
        let mut x = reply.clone();
        x[k] = v;
        b.kai.import_review(&b.store, &x.to_string()).unwrap_err().code
    };
    assert_eq!(change("fingerprint", json!("0".repeat(64))), "conflict");
    assert_eq!(change("revision_id", json!(format!("rev_{}", "a".repeat(32)))), "not_found");
    assert_eq!(change("revision_id", json!("../../x")), "not_found");
    assert_eq!(change("format", json!("other")), "unsupported");
    assert_eq!(change("verdict", json!("delete")), "invalid_argument");
    assert_eq!(change("extra", json!(1)), "invalid_argument");
    assert_eq!(change("comments", json!([{"text": " "}])), "invalid_argument");
    assert_eq!(change("comments", json!([{"text": "あ".repeat(2001)}])), "invalid_argument");
    assert_eq!(b.kai.import_review(&b.store, "ただの文").unwrap_err().code, "invalid_argument");
    assert_eq!(b.store.reviews().unwrap().len(), 1);
}

// Integrity: INV-004
#[test]
fn resending_an_export_without_pictures_returns_the_same_file() {
    let (b, c) = setup();
    let go = |frames: u32, pitch: f32| {
        let p: ReviewParams =
            serde_json::from_value(json!({"revision_ids": [c.revision_id], "frames": frames, "pitch_deg": pitch})).unwrap();
        b.kai.export_review(&b.store, p, JobOptions { request_id: Some("r".into()), retry_of: None })
    };
    let first = go(0, 18.0).unwrap();
    assert_eq!(first.status, kai_core::job::JobStatus::Succeeded, "{first:?}");
    assert_eq!(go(0, 18.0).unwrap().result, first.result);
    assert_eq!(std::fs::read_dir(b.store.root().join("exports")).unwrap().count(), 1);
    // 同じ依頼 ID の内容違いは、撮影ありに変えた場合も断る
    for (frames, pitch) in [(0, 20.0), (4, 18.0)] {
        assert_eq!(go(frames, pitch).unwrap_err().code, "idempotency_mismatch");
    }
}

// Integrity: INV-003
#[test]
fn unsent_comments_are_kept_per_revision() {
    // 形が同じでも別の版なら、下書きの保存先が違う
    let html = include_str!("../../../kai-core/assets/review.html");
    let key = html.lines().find(|l| l.starts_with("const key=")).unwrap();
    assert!(key.contains("r.id") && key.contains("r.fingerprint"), "{key}");
}

#[test]
fn the_page_is_told_the_limits_that_the_import_enforces() {
    let (b, c) = setup();
    let d = data(&page(&b, &c).1);
    let limit = |k: &str| d["limits"][k].as_u64().unwrap() as usize;
    let send = |comments: Vec<String>, around: usize| {
        let comments: Vec<Value> = comments.into_iter().map(|t| json!({"text": t})).collect();
        let r = &d["revisions"][0];
        let reply = json!({"format": "kai.review", "version": 1, "revision_id": r["id"], "fingerprint": r["fingerprint"], "verdict": "hold", "comments": comments, "created_at": "x"}).to_string();
        (reply.len(), b.kai.import_review(&b.store, &format!("{reply}{}", "x".repeat(around))).map(drop).map_err(|e| e.code))
    };
    // 画面が許すぎりぎりの返事は、会話の文が少し付いていても受け取れる
    assert_eq!(send(vec!["あ".into(); limit("comments")], 0).1, Ok(()));
    assert_eq!(send(vec!["あ".into(); limit("comments") + 1], 0).1, Err("invalid_argument".into()));
    let long = "あ".repeat(limit("text"));
    let fit = (1..).take_while(|n| send(vec![long.clone(); *n], 0).0 <= limit("bytes")).last().unwrap();
    assert_eq!(send(vec![long; fit], 4000).1, Ok(()));
}
