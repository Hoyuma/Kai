//! スマホへの受け渡し (ADR 0010、CONTRACTS §9)。何を、いつ送ってよいかをここで決める。
//! 通信と鍵の保管そのものは `Link` の向こう側 (kai-net) にある。

use crate::finals::Final;
use crate::job::{Job, JobStatus};
use crate::model::Revision;
use crate::review;
use crate::service::{PreviewItem, PreviewRequest, find_asset, pitch, yaw};
use crate::store::{Store, sha256};
use crate::window::{self, PanoramaRequest, Shown};
use crate::{Kai, KaiError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod delegated;
pub use delegated::WindowChoice;

pub(crate) const CHUNK: usize = 1024 * 1024;
/// 棚の一覧に出す説明の長さ。全文は中身の HTML にある
const NOTE: usize = 200;
pub const DAYS: std::ops::RangeInclusive<u32> = 1..=30;

/// 宛先と鍵。鍵を表示しないため、Debug は付けない。
#[derive(Clone, Serialize, Deserialize)]
pub struct Config {
    /// `https://<ホスト>`
    pub url: String,
    pub key: String,
    #[serde(default)]
    pub allow_ai: bool,
    /// スマホからの依頼を受け取るか。初めは入 (利用者の決定、契約 §19)
    #[serde(default = "yes")]
    pub accept_asks: bool,
}
fn yes() -> bool {
    true
}

pub struct Request<'a> {
    pub method: &'static str,
    /// `/` で始まる
    pub path: &'a str,
    pub key: &'a str,
    pub content_type: &'static str,
    pub body: &'a [u8],
}

/// 設定した 1 か所との通信と、宛先・鍵の保管。
pub trait Link: Send + Sync {
    /// 必ず https で送り、転送に従わずに (状態, 本文) を返す。
    fn send(&self, host: &str, r: &Request) -> Result<(u16, Vec<u8>)>;
    fn load(&self) -> Result<Option<Config>>;
    fn save(&self, c: Option<&Config>) -> Result<()>;
}

/// `https://<ホスト>` だけを認める。
pub fn check_url(text: &str) -> Result<String> {
    let t = text.trim();
    let t = t.strip_suffix('/').unwrap_or(t).to_ascii_lowercase();
    let label = |l: &str| {
        (1..=63).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') && !l.starts_with('-') && !l.ends_with('-')
    };
    let ok = t.strip_prefix("https://").is_some_and(|h| {
        h.len() <= 253
            && h.contains('.')
            && h.split('.').all(label)
            // 数字だけで終わるのは IP アドレス
            && h.rsplit('.').next().is_some_and(|l| l.bytes().any(|b| b.is_ascii_alphabetic()))
    });
    if ok {
        Ok(t)
    } else {
        Err(KaiError::invalid("宛先は https://<名前> の形で入れてください (例: https://kai-review.example.workers.dev)"))
    }
}

fn secret() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// 読み違えやすい I・L・O・U を除いた 8 文字 (40 ビット)。
fn new_code() -> String {
    const T: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    // UUID v4 の先頭 6 バイトは全部乱数
    let b = [uuid::Uuid::new_v4().into_bytes(), uuid::Uuid::new_v4().into_bytes()];
    (0..8).map(|i| T[usize::from(b[i / 4][i % 4] & 31)] as char).collect()
}

fn remote(status: u16, body: &[u8]) -> Result<Value> {
    let v: Option<Value> = serde_json::from_slice(body).ok();
    if (200..300).contains(&status) {
        return v.ok_or_else(|| KaiError::new("relay_failed", "預かり先の応答を読めませんでした"));
    }
    let e = v.as_ref().map(|v| &v["error"]);
    Err(match e.and_then(|e| Some((e["code"].as_str()?, e["message"].as_str()?))) {
        Some((c, m)) if c.len() <= 40 && m.chars().count() <= 200 => KaiError::new(c, m),
        _ => KaiError::new("relay_failed", format!("預かり先が要求を断りました (状態 {status})")),
    })
}

pub(crate) struct Peer<'a> {
    link: &'a dyn Link,
    pub(crate) config: Config,
}
impl Peer<'_> {
    pub(crate) fn call(&self, method: &'static str, path: &str, content_type: &'static str, body: &[u8]) -> Result<Value> {
        let host = self.config.url.strip_prefix("https://").ok_or_else(|| KaiError::corrupt("宛先の設定が壊れています"))?;
        let path = format!("/api/pc/{path}");
        let (status, body) = self.link.send(host, &Request { method, path: &path, key: &self.config.key, content_type, body })?;
        remote(status, &body)
    }
    pub(crate) fn json(&self, method: &'static str, path: &str, v: &Value) -> Result<Value> {
        self.call(method, path, "application/json", v.to_string().as_bytes())
    }
    pub(crate) fn get(&self, path: &str) -> Result<Value> {
        self.call("GET", path, "", &[])
    }
    fn delete(&self, path: &str) -> Result<Value> {
        self.call("DELETE", path, "", &[])
    }
}

/// 中身を分けて送り、最後に「全部送った」と伝える。`last` は、伝える直前の確認。
fn upload(p: &Peer, path: &str, about: &Value, page: &str, cover: &[u8], last: impl FnOnce() -> Result<()>) -> Result<Value> {
    let state = p.json("PUT", path, about)?;
    if state["state"] == "ready" {
        return Ok(state);
    }
    for (n, part) in page.as_bytes().chunks(CHUNK).enumerate() {
        p.call("PUT", &format!("{path}/{n}"), "application/octet-stream", part)?;
    }
    if !cover.is_empty() {
        p.call("PUT", &format!("{path}/cover"), "application/octet-stream", cover)?;
    }
    last()?;
    p.json("POST", &format!("{path}/ready"), &json!({}))
}

/// 預かり先でモデルを見分ける名前。作品の ID をそのまま見せない。
pub fn shelf_item(project_id: &str, asset_id: &str) -> String {
    sha256(json!([project_id, asset_id]).to_string().as_bytes())
}

/// いま、この版が決定版か。
fn decided(store: &Store, rev: &Revision) -> Result<Final> {
    store
        .last_final(&rev.asset_id)?
        .filter(|f| f.revision_id.as_ref() == Some(&rev.id))
        .ok_or_else(|| KaiError::new("not_final", "棚へ送れるのは、人が PC の画面で決めた決定版だけです"))
}

/// パスに入れる前に、種類と 16 進 32 桁であることを確かめる。
pub(crate) fn check_id(id: &str, prefix: &str) -> Result<()> {
    if crate::store::valid_id(id, prefix) { Ok(()) } else { Err(KaiError::not_found("指定したものがありません")) }
}

impl Kai {
    pub(crate) fn link(&self) -> Result<&dyn Link> {
        self.link.as_deref().ok_or_else(|| KaiError::new("unsupported", "この起動方法では、スマホへ送れません"))
    }
    pub(crate) fn peer(&self) -> Result<Peer<'_>> {
        let link = self.link()?;
        let config = link.load()?.ok_or_else(|| {
            KaiError::new(
                "not_configured",
                "スマホへの送り先が未設定です。PC の界の「スマホ」で設定してください。書き出した HTML はそのまま使えます",
            )
        })?;
        Ok(Peer { link, config })
    }
    /// 宛先・許可・端末は、画面の前の人だけが変えられる。
    pub(crate) fn only_ui(&self) -> Result<()> {
        if self.origin == "ui" {
            Ok(())
        } else {
            Err(KaiError::new("not_allowed", "これは、PC の界の画面からだけ変えられます"))
        }
    }

    /// 通信せずに、今の設定を返す。鍵は含めない。
    pub fn relay_settings(&self) -> Result<Value> {
        Ok(match self.link()?.load()? {
            Some(c) => {
                json!({"configured": true, "url": c.url, "allow_ai": c.allow_ai, "accept_asks": c.accept_asks, "key_hash": sha256(c.key.as_bytes())})
            }
            None => json!({"configured": false}),
        })
    }

    /// 宛先を決める。宛先が変わったら、前の鍵を新しい相手に見せないよう鍵も作り直す。
    pub fn relay_setup(&self, url: &str) -> Result<Value> {
        self.only_ui()?;
        let (link, url) = (self.link()?, check_url(url)?);
        let old = link.load()?;
        if old.as_ref().is_none_or(|c| c.url != url) {
            link.save(Some(&Config { url, key: secret(), allow_ai: false, accept_asks: old.is_none_or(|c| c.accept_asks) }))?;
        }
        self.relay_settings()
    }

    pub fn relay_allow_ai(&self, allow: bool) -> Result<()> {
        self.only_ui()?;
        let p = self.peer()?;
        p.link.save(Some(&Config { allow_ai: allow, ..p.config.clone() }))
    }

    pub fn relay_forget(&self) -> Result<()> {
        self.only_ui()?;
        self.link()?.save(None)
    }

    fn may_send(&self, p: &Peer) -> Result<()> {
        if self.origin == "ui" || p.config.allow_ai {
            return Ok(());
        }
        Err(KaiError::new("not_allowed", "AI からの送信は許可されていません。PC の界の「スマホ」で、人が許可できます"))
    }

    /// 成功した書き出しを読み、書き出したときのままかを確かめて、配る形にする。
    fn exported(&self, store: &Store, job_id: &str) -> Result<(Job, String)> {
        let job = store.job(job_id)?;
        let result = job.result.as_ref().filter(|_| job.kind == "review" && job.status == JobStatus::Succeeded);
        let result = result.ok_or_else(|| KaiError::invalid("送れるのは、完了した review_export のジョブだけです"))?;
        let again = || KaiError::conflict("書き出したファイルが無いか、書き出したときと違います。もう一度書き出してください");
        let (path, digest) = result["path"].as_str().zip(result["sha256"].as_str()).ok_or_else(again)?;
        let html = std::fs::read(store.path(path)?).map_err(|_| again())?;
        if sha256(&html) != digest {
            return Err(again());
        }
        let page = review::for_relay(&String::from_utf8(html).map_err(|_| again())?).ok_or_else(again)?;
        Ok((job, page))
    }

    /// 決定版の書き出しを棚へ送る。全部届くまで、棚は前の版のまま。
    pub fn send_to_shelf(&self, store: &Store, job_id: &str, request_id: Option<&str>) -> Result<Value> {
        let p = self.peer()?;
        self.may_send(&p)?;
        let (job, page) = self.exported(store, job_id)?;
        let first = job.params["revision_ids"][0].as_str().ok_or_else(|| KaiError::corrupt("書き出しの記録に版がありません"))?;
        let rev = store.revision(first)?;
        let f = decided(store, &rev)?;
        let snap = store.load()?;
        let asset = find_asset(&snap.state, &rev.asset_id)?;
        let cover = self.cover(store, &rev)?;

        let id = format!("shf_{}", &sha256(json!([job.id, request_id, p.config.key, f.seq]).to_string().as_bytes())[..32]);
        let about = json!({"digest": sha256(page.as_bytes()), "size": page.len(), "cover": cover.len(), "seq": f.seq,
            "item": shelf_item(&snap.project.id, &asset.id),
            "about": {"project": snap.project.name, "model": asset.name, "number": rev.number, "note": rev.note.chars().take(NOTE).collect::<String>(),
                "size": rev.measurement.size, "triangles": rev.measurement.triangles, "status": rev.status}});
        // 送っている間に決め直されていたら、棚を替えない
        let state = upload(&p, &format!("shelf/{id}"), &about, &page, &cover, || match decided(store, &rev)? {
            now if now.seq == f.seq => Ok(()),
            _ => Err(KaiError::conflict("送っている間に決定版が変わりました。もう一度送ってください")),
        });
        state.map_err(|e| match e.code.as_str() {
            "not_found" => KaiError::new("unsupported", "預かり先が古く、棚に対応していません。cloud/ を配置し直してください"),
            _ => e,
        })?;
        Ok(
            json!({"shelf_id": id, "url": format!("{}/s/{id}", p.config.url), "title": format!("{} r{}", asset.name, rev.number), "bytes": page.len()}),
        )
    }

    /// 世界を全周の画像にして、窓に出す。人が画面で見ていた世代だけを送れる (INV-018)。
    pub fn send_world(&self, store: &Store, seen: &crate::model::WorldRef, request_id: Option<&str>) -> Result<Value> {
        let world_id = seen.id.as_str();
        self.only_ui()?;
        let p = self.peer()?;
        let r = self.renderer.as_ref().ok_or_else(|| KaiError::new("unsupported", "この起動方法では、世界を描けません"))?;
        let (at, s) = Self::shot_world(store, world_id)?;
        if at.generation != seen.generation || at.head != seen.head {
            return Err(KaiError::conflict("見ていた後に、この世界が変わりました。画面で確かめてから、もう一度出してください"));
        }
        // 使用中のカメラを、最初に立つ場所にする
        let mut cameras: Vec<_> = s.cameras.iter().collect();
        cameras.sort_by_key(|c| s.active_camera.as_ref() != Some(&c.id));
        if cameras.is_empty() {
            return Err(KaiError::invalid("立つ場所がありません。先に「撮影」で、撮影用カメラを置いてください"));
        }
        let left_out = cameras.len().saturating_sub(window::MAX_PLACES);
        cameras.truncate(window::MAX_PLACES);
        window::accepted(&p)?;

        let frame = self.frame(store, &s, None)?;
        window::complete(&frame)?;
        let places: Vec<_> = cameras.iter().map(|c| (c.name.clone(), c.view(None, s.environment.exposure_ev))).collect();
        let project = store.load()?.project;
        let (page, flat) =
            window::html(&project.name, &s.name, &places, |views, size| r.panorama(&PanoramaRequest { frame: &frame, views, size }))?;
        let cover = if flat.len() <= CHUNK { flat } else { vec![] };

        let item = shelf_item(&project.id, world_id);
        let id = format!("shf_{}", &sha256(json!([item, request_id, p.config.key, at.generation, at.head]).to_string().as_bytes())[..32]);
        let names: Vec<&String> = places.iter().map(|p| &p.0).collect();
        let about = json!({"digest": sha256(page.as_bytes()), "size": page.len(), "cover": cover.len(), "seq": at.generation, "item": item,
            "about": {"kind": "world", "project": project.name, "model": s.name, "places": names, "stills": true}});
        // 出した後では、どのカメラだったかを取り戻せないので、先に残す
        let cameras = cameras.iter().map(|c| c.id.clone()).collect();
        store.keep_window(&Shown::new(&id, &at, cameras))?;
        upload(&p, &format!("shelf/{id}"), &about, &page, &cover, || Ok(()))?;
        Ok(
            json!({"shelf_id": id, "url": format!("{}/s/{id}", p.config.url), "title": s.name, "bytes": page.len(), "places": names, "left_out": left_out}),
        )
    }

    /// 棚の表紙。大きすぎるものは付けない。
    fn cover(&self, store: &Store, rev: &Revision) -> Result<Vec<u8>> {
        let r = self.renderer.as_ref().ok_or_else(|| KaiError::new("unsupported", "この起動方法では、表紙を描けません"))?;
        let items = vec![PreviewItem { model: self.model(store, rev)?, world: glam::Mat4::IDENTITY, material: None }];
        let png = r.render(&PreviewRequest { items, width: 640, height: 480, yaw_deg: yaw(), pitch_deg: pitch(), wireframe: false })?;
        Ok(if png.len() <= CHUNK { png } else { vec![] })
    }

    /// 棚から外す。PC の原本と決定は変わらない。外せるのは人だけ (INV-015)。
    pub fn remove_from_shelf(&self, id: &str) -> Result<()> {
        self.only_ui()?;
        check_id(id, "shf")?;
        self.peer()?.delete(&format!("shelf/{id}")).map(drop)
    }

    /// 成功した書き出しを 1 つ送る。同じ書き出しと依頼 ID なら、何度送っても 1 つ。
    pub fn share_review(&self, store: &Store, job_id: &str, days: u32, request_id: Option<&str>) -> Result<Value> {
        let p = self.peer()?;
        self.may_send(&p)?;
        if !DAYS.contains(&days) {
            return Err(KaiError::invalid("期限は 1〜30 日で指定してください"));
        }
        let (job, page) = self.exported(store, job_id)?;
        let project = store.load()?.project;
        let mut numbers = Vec::new();
        let mut item = None;
        for id in job.params["revision_ids"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let r = store.revision(id)?;
            numbers.push(format!("r{}", r.number));
            item.get_or_insert_with(|| shelf_item(&project.id, &r.asset_id));
        }
        let title = format!("{} {}", project.name, numbers.join("・"));
        let id = format!("shr_{}", &sha256(json!([job.id, request_id, p.config.key]).to_string().as_bytes())[..32]);
        let about = json!({"digest": sha256(page.as_bytes()), "size": page.len(), "title": title, "days": days, "item": item});
        let state = upload(&p, &format!("reviews/{id}"), &about, &page, &[], || Ok(()))?;
        Ok(json!({"share_id": id, "url": format!("{}/r/{id}", p.config.url), "title": title, "bytes": page.len(),
            "expires_at": state["expires"].as_u64().map(crate::time::iso)}))
    }

    /// 預けているレビューと、登録した端末。
    pub fn relay_state(&self) -> Result<Value> {
        let p = self.peer()?;
        let s = p.get("state")?;
        let at = |v: &Value| v.as_u64().map(crate::time::iso);
        let list = |k: &str| s[k].as_array().cloned().unwrap_or_default();
        let shares: Vec<Value> = list("reviews")
            .iter()
            .map(|r| {
                json!({"share_id": r["id"], "title": r["title"], "state": r["state"], "bytes": r["size"], "expires_at": at(&r["expires"]),
                    "url": r["id"].as_str().map(|id| format!("{}/r/{id}", p.config.url))})
            })
            .collect();
        let devices: Vec<Value> = list("devices")
            .iter()
            .map(|d| json!({"device_id": d["id"], "name": d["name"], "registered_at": at(&d["created"]), "last_seen_at": at(&d["seen"])}))
            .collect();
        // 棚の口が無い古い預かり先では null
        let shelf: Option<Vec<Value>> = s["shelf"].as_array().map(|v| {
            v.iter()
                .map(|x| {
                    json!({"shelf_id": x["id"], "item": x["item"], "about": x["about"], "seq": x["seq"], "group": x["group"], "bytes": x["size"], "sent_at": at(&x["created"]),
                        "url": x["id"].as_str().map(|id| format!("{}/s/{id}", p.config.url))})
                })
                .collect()
        });
        // 依頼の口が無い古い預かり先では null
        let asks = s["asks"].as_array().map(|v| {
            v.iter()
                .map(|a| {
                    json!({"ask_id": a["id"], "about": a["about"], "shape": a["shape"], "quality": a["quality"], "state": a["state"], "reason": a["reason"],
                        "sha256": a["sha256"], "asked_at": at(&a["created"]), "changed_at": at(&a["changed"])})
                })
                .collect::<Vec<_>>()
        });
        Ok(
            json!({"asks": asks, "shares": shares, "shelf": shelf, "shelf_ready": s["shelf_ready"], "devices": devices, "waiting_replies": s["replies"], "allow_ai": p.config.allow_ai}),
        )
    }

    /// 取り消す。預けた中身はすぐ消え、同じ依頼では復活しない。
    pub fn revoke_share(&self, id: &str) -> Result<()> {
        check_id(id, "shr")?;
        self.peer()?.delete(&format!("reviews/{id}")).map(drop)
    }

    /// 返事を、対象の版を持つプロジェクトへ残す。残せてから預かり先を消す。
    /// `opened` は、保存先の外のフォルダから開いているプロジェクト。
    pub fn receive_replies(&self, opened: &[Store]) -> Result<Value> {
        let p = self.peer()?;
        let (mut received, mut waiting, mut after) = (Vec::new(), Vec::new(), 0);
        loop {
            let got = p.get(&format!("replies/{after}"))?;
            let list = got["replies"].as_array().cloned().unwrap_or_default();
            for r in &list {
                let (id, body) = (r["id"].as_str().unwrap_or(""), r["body"].as_str().unwrap_or(""));
                check_id(id, "rpl")?;
                match self.file_reply(body, opened) {
                    Ok((project, review)) => {
                        p.delete(&format!("replies/{id}"))?;
                        received.push(json!({"project": project, "review": review}));
                    }
                    Err(e) => waiting.push(json!({"reply_id": id, "error": e})),
                }
            }
            match got["next"].as_u64() {
                Some(n) if n > after && !list.is_empty() => after = n,
                _ => return Ok(json!({"received": received, "waiting": waiting})),
            }
        }
    }

    fn file_reply(&self, body: &str, opened: &[Store]) -> Result<(String, review::Review)> {
        let id = review::parse(body)?.revision_id;
        if let Some(store) = opened.iter().find(|s| s.revision(&id).is_ok()) {
            return Ok((store.load()?.project.name, self.import_review(store, body)?));
        }
        for name in self.list_projects()?.iter().filter_map(|v| v["project"].as_str()) {
            let Ok(store) = self.open_project(name) else { continue };
            if store.revision(&id).is_ok() {
                return Ok((name.into(), self.import_review(&store, body)?));
            }
        }
        Err(KaiError::not_found(
            "この返事の対象の版が、この保存先のプロジェクトにありません。ほかのフォルダの作品なら、界で開くと受け取れます",
        ))
    }

    /// 端末を 1 台登録するためのコード。前のコードは使えなくなる。
    pub fn relay_code(&self) -> Result<String> {
        self.only_ui()?;
        let code = new_code();
        self.peer()?.json("PUT", "code", &json!({"hash": sha256(code.as_bytes())}))?;
        Ok(code)
    }

    pub fn remove_device(&self, id: &str) -> Result<()> {
        self.only_ui()?;
        check_id(id, "dev")?;
        self.peer()?.delete(&format!("devices/{id}")).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Integrity: INV-010
    #[test]
    fn only_an_https_host_can_be_the_destination() {
        assert_eq!(check_url(" https://Kai-Review.Example.workers.dev/ ").unwrap(), "https://kai-review.example.workers.dev");
        for bad in [
            "",
            "http://a.example",
            "https://",
            "https://localhost",
            "https://127.0.0.1",
            "https://a.example:8443",
            "https://a.example/x",
            "https://u@a.example",
            "https://a.example?x",
            "https://a..example",
            "https://a.example\r\nx: y",
            "https://-a.example",
        ] {
            assert!(check_url(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn codes_are_eight_readable_letters() {
        let c = new_code();
        assert!(c.len() == 8 && c.bytes().all(|b| b.is_ascii_alphanumeric() && !b"ILOU".contains(&b)), "{c}");
        assert_ne!(c, new_code());
        assert_eq!(secret().len(), 64);
    }
}
