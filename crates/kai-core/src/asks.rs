//! 依頼: スマホで選んだ場所の静止画を、PC が描いて返す (ADR 0021、CONTRACTS §19)。
//! 途中の状態は覚えない。確かめるたびに、預かり先の依頼と手元の処理を突き合わせる。

use crate::job::{Job, JobStatus, Owner};
use crate::relay::{CHUNK, Peer, check_id};
use crate::service::{JobOptions, from_params};
use crate::store::{Store, sha256};
use crate::window::{Shown, complete};
use crate::world::{Quality, View, WorldRequest};
use crate::{Kai, KaiError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

/// 処理の種類
pub const KIND: &str = "phone_still";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Wide,
    Tall,
    Square,
}
impl Shape {
    pub fn size(self) -> (u32, u32) {
        match self {
            Self::Wide => (1920, 1080),
            Self::Tall => (1080, 1920),
            Self::Square => (1440, 1440),
        }
    }
    /// 縦長は、カメラを縦に構えたのと同じ。長い辺に、横長のときと同じ広さを写す。
    fn frame(self, v: View) -> View {
        match self {
            Self::Tall => View { yfov: 2.0 * ((v.yfov * 0.5).tan() * 16.0 / 9.0).atan(), ..v },
            _ => v,
        }
    }
}

/// 預かり先から届く依頼。選択肢の外の値は、ここで読めずに断られる。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    #[serde(rename = "id")]
    _id: String,
    up: String,
    place: usize,
    shape: Shape,
    quality: Quality,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StillParams {
    world_id: String,
    /// 窓に出したときの世代。違えば描かない
    generation: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    head: Option<crate::model::HeadRef>,
    camera_id: String,
    shape: Shape,
    quality: Quality,
}

/// スマホへ伝える、失敗の理由の種類。文章は送らない (INV-018)。
fn reason(e: &KaiError) -> &'static str {
    match e.code.as_str() {
        "conflict" => "changed",
        "incomplete" => "incomplete",
        "not_found" | "corrupt" => "missing",
        "interrupted" => "interrupted",
        "limit_exceeded" => "full",
        _ => "failed",
    }
}

impl Peer<'_> {
    fn end(&self, id: &str, by: &str, state: &str, reason: &str) -> Result<()> {
        settled(self.json("POST", &format!("asks/{id}/end"), &json!({"by": by, "state": state, "reason": reason}))).map(drop)
    }
}

/// 確かめている間に取り消されたものは、失敗ではない。
fn settled(r: Result<Value>) -> Result<Option<Value>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(e) if ["gone", "conflict"].contains(&e.code.as_str()) => Ok(None),
        Err(e) => Err(e),
    }
}

impl Kai {
    /// 依頼を受け取るかどうか。変えられるのは、画面の前の人だけ (INV-021)。
    pub fn relay_accept_asks(&self, accept: bool) -> Result<()> {
        self.only_ui()?;
        let mut p = self.peer()?;
        p.config.accept_asks = accept;
        self.link()?.save(Some(&p.config))?;
        // すぐ伝える。届かなければ、次に確かめるときに伝わる
        let _ = self.poll(&p);
        Ok(())
    }

    /// 預かり先が PC を見分ける名前。同じ PC の同じ保存先なら、開き直しても変わらない。
    fn taker(&self, p: &Peer) -> String {
        let pc = std::env::var("COMPUTERNAME").unwrap_or_default();
        sha256(json!([p.config.key, pc, self.workspace]).to_string().as_bytes())
    }

    fn poll(&self, p: &Peer) -> Result<Value> {
        p.json("POST", "asks/poll", &json!({"by": self.taker(p), "accept": p.config.accept_asks})).map_err(|e| match e.code.as_str() {
            "not_found" => KaiError::new("unsupported", "預かり先が古く、依頼に対応していません。cloud/ を配置し直してください"),
            _ => e,
        })
    }

    /// 依頼を 1 度だけ確かめて、進められるところまで進める。描き終わるのは待たない。
    /// `opened` は、保存先の外のフォルダから開いている作品。
    pub fn serve_asks(&self, opened: &[Store]) -> Result<Value> {
        self.only_ui()?;
        let p = self.peer()?;
        let by = self.taker(&p);
        let got = self.poll(&p)?;
        let list = |k: &str| got[k].as_array().cloned().unwrap_or_default();
        let (mut news, mut active) = (Vec::new(), false);
        for a in list("stopped") {
            let id = a["id"].as_str().unwrap_or("");
            check_id(id, "ask")?;
            // どの作品のものか分からなければ、描き始めてもいない
            if let Some((store, _)) = self.shown(id, a["up"].as_str().unwrap_or(""), opened)
                && let Some(job) = store.asked(id)?
            {
                store.request_cancel(&job.id)?;
            }
            p.end(id, &by, "cancelled", "")?;
            news.push(json!({"ask_id": id, "state": "cancelled"}));
        }
        let mut todo = list("taken");
        // 1 つずつ描く。受け取りすぎると、ほかの PC が空いていても待たせる
        let waiting = if todo.is_empty() && p.config.accept_asks { list("waiting") } else { vec![] };
        for a in waiting {
            let id = a["id"].as_str().unwrap_or("");
            check_id(id, "ask")?;
            // ほかの PC や保存先の作品から出した窓なら、その界が受け取るまで残しておく
            if self.shown(id, a["up"].as_str().unwrap_or(""), opened).is_none() {
                continue;
            }
            if settled(p.json("POST", &format!("asks/{id}/take"), &json!({"by": by})))?.is_some() {
                todo.push(a);
                break;
            }
        }
        for a in todo {
            let id = a["id"].as_str().unwrap_or("").to_string();
            check_id(&id, "ask")?;
            let v = match self.advance(&p, &by, &id, a, opened)? {
                Ok(v) => v,
                Err(e) => {
                    p.end(&id, &by, "failed", reason(&e))?;
                    json!({"ask_id": id, "state": "failed", "error": e})
                }
            };
            active |= ["started", "drawing"].contains(&v["state"].as_str().unwrap_or(""));
            if v["state"] != "drawing" {
                news.push(v);
            }
        }
        Ok(json!({"news": news, "active": active}))
    }

    /// 受け取った依頼を 1 つ進める。外側の失敗は通信などで、次に確かめるときにやり直す。
    /// 内側の失敗は依頼そのものの失敗で、スマホへ理由を返す。
    fn advance(&self, p: &Peer, by: &str, id: &str, ask: Value, opened: &[Store]) -> Result<Result<Value>> {
        let ask: Ask = match serde_json::from_value(ask) {
            Ok(a) => a,
            Err(_) => return Ok(Err(KaiError::invalid("選べる物の外の依頼が届いたので、断りました"))),
        };
        if ask.quality == Quality::Draft {
            return Ok(Err(KaiError::invalid("選べる画質の外の依頼が届いたので、断りました")));
        }
        let Some((store, shown)) = self.shown(id, &ask.up, opened) else {
            return Ok(Err(KaiError::not_found("この窓を出した記録が、この保存先の作品にありません")));
        };
        let Some(camera) = shown.cameras.get(ask.place) else {
            return Ok(Err(KaiError::invalid("窓に無い場所の依頼が届いたので、断りました")));
        };
        let params = json!(StillParams {
            world_id: shown.world_id,
            generation: shown.generation,
            head: shown.head,
            camera_id: camera.clone(),
            shape: ask.shape,
            quality: ask.quality
        });
        // 同じ依頼から作れる処理は 1 つだけ。2 つの界が同時に来ても、2 枚描かない (INV-004・INV-021)
        let job = match store.replay_job("kai", KIND, &params, Some(id)) {
            Ok(j) => j,
            Err(e) if ["idempotency_mismatch", "corrupt"].contains(&e.code.as_str()) => return Ok(Err(e)),
            // 記録を一時的に読めなかっただけなら、次に確かめるときにやり直す
            Err(e) => return Err(e),
        };
        let Some(job) = job else {
            let mut phone = self.clone();
            phone.origin = "phone";
            let opt = JobOptions { request_id: Some(id.into()), retry_of: None };
            return Ok(phone.start_job(&store, "kai", KIND, params, None, opt).map(|_| json!({"ask_id": id, "state": "started"})));
        };
        match job.status {
            JobStatus::Queued | JobStatus::Running => Ok(Ok(json!({"ask_id": id, "state": "drawing"}))),
            JobStatus::Succeeded => self.deliver(p, by, id, &store, &job),
            // 人が PC で中止したときだけ「取り消し」。界を閉じて止まったものは、途中で止まった失敗
            JobStatus::Cancelled if store.cancel_requested(&job.id) => {
                p.end(id, by, "cancelled", "")?;
                Ok(Ok(json!({"ask_id": id, "state": "cancelled"})))
            }
            JobStatus::Cancelled | JobStatus::Interrupted => Ok(Err(KaiError::new("interrupted", "描いている途中で、界が閉じました"))),
            JobStatus::Failed => Ok(Err(job.error.unwrap_or_else(|| KaiError::new("internal", job.message)))),
        }
    }

    /// 描いた絵の、同じバイト列を預ける。
    fn deliver(&self, p: &Peer, by: &str, id: &str, store: &Store, job: &Job) -> Result<Result<Value>> {
        let r = job.result.clone().unwrap_or_default();
        let digest = r["sha256"].as_str().unwrap_or("");
        let bytes = r["path"].as_str().and_then(|f| std::fs::read(store.path(f).ok()?).ok()).filter(|b| sha256(b) == digest);
        let Some(bytes) = bytes else {
            return Ok(Err(KaiError::not_found("描いた絵が無いか、描いたときと違うので、送りませんでした")));
        };
        let send = || {
            p.json("PUT", &format!("asks/{id}"), &json!({"by": by, "digest": digest, "size": bytes.len()}))?;
            for (n, part) in bytes.chunks(CHUNK).enumerate() {
                p.call("PUT", &format!("asks/{id}/{n}"), "application/octet-stream", part)?;
            }
            p.json("POST", &format!("asks/{id}/done"), &json!({"by": by}))
        };
        Ok(match settled(send()) {
            Ok(Some(_)) => Ok(json!({"ask_id": id, "state": "done", "path": r["path"], "place": r["place"], "world": r["world"]})),
            // 送る間に取り消された。PC の絵は残る
            Ok(None) => Ok(json!({"ask_id": id, "state": "cancelled"})),
            Err(e) if ["limit_exceeded", "unavailable"].contains(&e.code.as_str()) => Err(e),
            Err(e) => return Err(e),
        })
    }

    /// その窓を出した作品。複製した作品には同じ記録があるので、もう描き始めたもの、出したときのままのものを先に選ぶ。
    fn shown(&self, ask: &str, up: &str, opened: &[Store]) -> Option<(Store, Shown)> {
        let listed = self.list_projects().unwrap_or_default();
        let listed = listed.iter().filter_map(|v| self.open_project(v["project"].as_str()?).ok());
        let mut all: Vec<_> = opened.iter().cloned().chain(listed).filter_map(|s| s.window(up).ok().flatten().map(|w| (s, w))).collect();
        all.sort_by_cached_key(|(s, w)| {
            let same =
                Self::shot_world(s, &w.world_id).is_ok_and(|(at, ..)| at.generation == w.generation && Some(&at.head) == w.head.as_ref());
            // 記録を読めないものも、描き始めたものとして扱う。ほかの複製で 2 枚目を描かない
            (s.asked(ask).is_ok_and(|j| j.is_none()), !same, s.root().to_path_buf())
        });
        all.into_iter().next()
    }

    /// 見せた世界のままなら、その場所から 1 枚描く。
    pub(crate) fn run_still(&self, store: &Store, owner: &mut Owner, job: &Job) -> Result<Value> {
        let p: StillParams = from_params(&job.params)?;
        let r = self.renderer.clone().ok_or_else(|| KaiError::new("unsupported", "この起動方法では、世界を描けません"))?;
        owner.progress(Some(0.1), "世界を読み込んでいます");
        let (at, s) = Self::shot_world(store, &p.world_id)?;
        if at.generation != p.generation || p.head.as_ref() != Some(&at.head) {
            return Err(KaiError::conflict("窓に出した後に世界が変わったので、描きませんでした。もう一度「スマホの窓に出す」と頼めます"));
        }
        let camera = s.camera(Some(&p.camera_id))?;
        let frame = self.frame(store, &s, None)?;
        complete(&frame)?;
        owner.progress(Some(0.4), "描いています");
        let ((width, height), view) = (p.shape.size(), p.shape.frame(camera.view(None, s.environment.exposure_ev)));
        let img = r.render_world(&WorldRequest { frame: &frame, view, width, height, quality: p.quality, linear: false })?;
        if let Some(w) = img.problems.first() {
            return Err(KaiError::new("incomplete", format!("描けないものがあるので、送りませんでした: {w}")));
        }
        if owner.cancelled() || self.stopping.load(Ordering::Relaxed) {
            return Err(KaiError::new("cancelled", "描いている間に中止しました"));
        }
        owner.job.warnings = frame.warnings;
        let path = self.write_new(store, "derived", &format!("phone-{}.png", &job.id[4..]), &img.png)?;
        Ok(json!({"path": path, "sha256": sha256(&img.png), "bytes": img.png.len(), "width": width, "height": height,
            "world": s.name, "place": camera.name, "generation": at.generation}))
    }
}

impl Store {
    /// 依頼から作った処理。
    fn asked(&self, ask: &str) -> Result<Option<Job>> {
        self.requested_job("kai", KIND, ask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Mat4;

    #[test]
    fn a_tall_picture_is_the_camera_held_upright() {
        let v = View { pose: Mat4::IDENTITY, yfov: 0.6, near: 0.1, exposure_ev: 0.0 };
        let half = |s: Shape| {
            let ((w, h), t) = (s.size(), (s.frame(v).yfov * 0.5).tan());
            (t * w as f32 / h as f32, t)
        };
        let (wide, tall) = (half(Shape::Wide), half(Shape::Tall));
        assert!((wide.0 - tall.1).abs() < 1e-5 && (wide.1 - tall.0).abs() < 1e-5, "縦横が入れ替わる: {wide:?} {tall:?}");
        assert!((half(Shape::Square).1 - wide.1).abs() < 1e-6);
    }
}
