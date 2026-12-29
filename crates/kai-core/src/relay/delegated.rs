//! 本人が指定した端末と視点だけに、確認済みの版を一度届ける (ADR 0056)。
use super::{CHUNK, Config, Peer, check_url};
use crate::model::FileRole;
use crate::store::{sha256, valid_id};
use crate::time::now_ms;
use crate::window::{self, PanoramaRequest};
use crate::world::WorldState;
use crate::{Kai, KaiError, Result, Store};
use kai_geom::terrain::Relief;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowChoice {
    pub world_id: String,
    pub base_generation: u64,
    pub camera_ids: Vec<String>,
    pub device_id: String,
}

struct Plan {
    state: WorldState,
    project: String,
    scope: Value,
    ticket: String,
    target: String,
}

fn id(text: &str, prefix: &str) -> Result<()> {
    if valid_id(text, prefix) && !text.bytes().any(|b| b.is_ascii_uppercase()) {
        Ok(())
    } else {
        Err(KaiError::invalid("端末番号または依頼番号の形式が違います"))
    }
}

fn check_label(s: &str) -> Result<()> {
    // 端末で方向や改行を変える制御文字を許さない。
    if s.trim().is_empty()
        || s.encode_utf16().count() > 200
        || s.chars().any(|c| c.is_control() || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return Err(KaiError::invalid("作品・世界・視点の名前を端末で確認できません。長さや制御文字を確認してください"));
    }
    Ok(())
}

fn revisions(store: &Store, s: &WorldState) -> Result<Vec<Value>> {
    if s.nodes.iter().any(|n| n.revision.is_some() != n.asset.is_some()) {
        return Err(KaiError::corrupt("配置のモデルまたは版がありません"));
    }
    if let Some(h) = &s.environment.hdri {
        store.resource(&h.resource)?;
    }
    if let Some(Relief::HeightMap { resource, .. }) = s.terrain.as_ref().map(|t| &t.relief) {
        store.resource(resource)?;
    }
    s.revisions()
        .into_iter()
        .map(|(asset, revision)| {
            let rev = store.revision(revision)?;
            if rev.asset_id != asset || rev.id != revision {
                return Err(KaiError::corrupt("世界の固定版とモデルが一致しません"));
            }
            if rev.recipe.is_none() {
                store.revision_file(&rev, FileRole::Display)?;
            }
            // 生成形状では同じ番号の recipe の変更も検出する。送付するのは scope の指紋だけ。
            let hash = sha256(&serde_json::to_vec(&rev).map_err(|_| KaiError::corrupt("固定版の記録を読めません"))?);
            Ok(json!({"asset_id":asset,"revision_id":revision,"sha256":hash}))
        })
        .collect()
}

impl WindowChoice {
    fn plan(&self, store: &Store, config: &Config) -> Result<Plan> {
        id(&self.device_id, "dev")?;
        if !(1..=window::MAX_PLACES).contains(&self.camera_ids.len())
            || self.camera_ids.iter().enumerate().any(|(i, c)| self.camera_ids[..i].contains(c))
        {
            return Err(KaiError::invalid("視点は重複なく 1〜8 か所を順に指定してください"));
        }
        if check_url(&config.url)? != config.url || config.key.is_empty() {
            return Err(KaiError::corrupt("送り先の設定を確認してください"));
        }
        let snap = store.load()?;
        let project = snap.project;
        let (at, state, warnings) = store.load_world(&project, &self.world_id)?;
        if !snap.warnings.is_empty() || !warnings.is_empty() {
            return Err(KaiError::corrupt("復旧した作品や世界は送れません"));
        }
        if self.base_generation != at.generation {
            return Err(KaiError::conflict("世界の世代が変わりました"));
        }
        check_label(&project.name)?;
        check_label(&state.name)?;
        let names = self
            .camera_ids
            .iter()
            .map(|c| {
                let name = &state.camera(Some(c))?.name;
                check_label(name)?;
                if state.cameras.iter().filter(|other| other.name.trim() == name.trim()).count() != 1 {
                    return Err(KaiError::invalid("同じ名前の視点があります。本人が区別できる名前に変更してください"));
                }
                Ok(name)
            })
            .collect::<Result<Vec<_>>>()?;
        let scope = json!({"project_id":project.id,"project_head":project.head,"project_generation":project.generation,
            "world_id":at.id,"generation":at.generation,"head":at.head,"revisions":revisions(store,&state)?,
            "camera_ids":self.camera_ids,"device_id":self.device_id,"origin":config.url,
            "key_id":sha256(json!(["kai.window.key",config.key]).to_string().as_bytes())});
        let ticket = json!([
            "kai.window.1",
            config.url,
            self.device_id,
            project.name,
            state.name,
            at.generation,
            names,
            sha256(scope.to_string().as_bytes())
        ])
        .to_string();
        let target = sha256(ticket.as_bytes());
        Ok(Plan { state, project: project.name, scope, ticket, target })
    }
}

fn require(allowed: bool) -> Result<()> {
    if allowed {
        Ok(())
    } else {
        Err(KaiError::new("not_allowed", "端末の依頼、許可、期限、宛先と対象を確認してください"))
    }
}

impl Kai {
    /// 通信せず、本人の端末で照合できる依頼文を作る。ここでは許可を発行しない。
    pub fn plan_window(&self, store: &Store, choice: &WindowChoice) -> Result<Value> {
        let p = self.peer()?;
        let plan = choice.plan(store, &p.config)?;
        Ok(json!({"ticket":plan.ticket,"target":plan.target,"allow_ai":p.config.allow_ai}))
    }

    pub fn send_requested_window(&self, store: &Store, choice: &WindowChoice, ticket: &str, grant_id: &str) -> Result<Value> {
        id(grant_id, "win")?;
        let p = self.peer()?;
        require(matches!(self.origin, "mcp" | "cli") && p.config.allow_ai)?;
        let plan = choice.plan(store, &p.config)?;
        require(plan.ticket == ticket)?;
        let path = format!("windows/{grant_id}");
        let grant = p.get(&path).map_err(|e| match e.code.as_str() {
            "not_found" => KaiError::new("unsupported", "預かり先が端末ごとの窓の受け取りに対応していません"),
            _ => e,
        })?;
        let expires = grant["expires"].as_u64().unwrap_or_default();
        require(
            grant["state"] == "approved" && grant["target"] == plan.target && grant["device_id"] == choice.device_id && expires > now_ms(),
        )?;
        // 依頼ごとに新規記録を作る。過去の試行や通信途絶を上書き・再開しない。
        std::fs::create_dir_all(store.path("windows")?)?;
        let record = json!({"grant_id":grant_id,"target":plan.target,"scope":plan.scope,"ticket":ticket,
            "origin":self.origin,"state":"approved","at":now_ms(),"expires":expires});
        self.write_new(store, "windows", &format!("{grant_id}-approved.json"), record.to_string().as_bytes())?;
        let send = Delivery { peer: p, choice, plan, expires, path };
        let result = send.deliver(self, store);
        let receipt = json!({"grant_id":grant_id,"target":send.plan.target,"device_id":choice.device_id,"at":now_ms(),
            "state":if result.is_ok() {"ready"}else{"unconfirmed"},"delivery":result.as_ref().ok()});
        self.write_new(store, "windows", &format!("{grant_id}-result.json"), receipt.to_string().as_bytes())
            .map_err(|_| KaiError::new("io", "送信結果の保存に失敗しました。再送せず本人の端末で確認してください"))?;
        result.map(|_| receipt)
    }
}

struct Delivery<'a> {
    peer: Peer<'a>,
    choice: &'a WindowChoice,
    plan: Plan,
    expires: u64,
    path: String,
}

impl Delivery<'_> {
    fn allowed(&self, k: &Kai) -> Result<()> {
        let c = k.peer()?.config;
        require(c.allow_ai && c.url == self.peer.config.url && c.key == self.peer.config.key && now_ms() < self.expires)
    }

    fn deliver(&self, k: &Kai, store: &Store) -> Result<Value> {
        self.allowed(k)?;
        let r = k.renderer.as_ref().ok_or_else(|| KaiError::new("unsupported", "この起動方法では世界を描けません"))?;
        let s = &self.plan.state;
        // 内部 ID が同じ作業用複製どうしでモデルを取り違えない。
        let fresh = Kai::new(k.workspace.clone(), k.origin);
        let frame = fresh.collect_frame(store, s, None, true)?;
        window::complete(&frame)?;
        let views = self
            .choice
            .camera_ids
            .iter()
            .map(|id| {
                let c = s.camera(Some(id))?;
                Ok((c.name.clone(), c.view(None, s.environment.exposure_ev)))
            })
            .collect::<Result<Vec<_>>>()?;
        let (page, _) =
            window::html(&self.plan.project, &s.name, &views, |views, size| r.panorama(&PanoramaRequest { frame: &frame, views, size }))?;
        let digest = sha256(page.as_bytes());
        let about = json!({"target":self.plan.target,"device_id":self.choice.device_id,"digest":digest,"size":page.len()});
        // 編集と競合する長い描画が終わってから、公開完了までだけ編集を止める。
        let _guard = store.begin()?;
        let verify = || {
            require(self.choice.plan(store, &self.peer.config)?.ticket == self.plan.ticket)?;
            self.allowed(k)
        };
        verify()?;
        let path = &self.path;
        require(self.peer.json("PUT", path, &about)?["state"] == "open")?;
        for (n, part) in page.as_bytes().chunks(CHUNK).enumerate() {
            self.allowed(k)?;
            require(self.peer.call("PUT", &format!("{path}/{n}"), "application/octet-stream", part)?["ok"] == true)?;
        }
        verify()?;
        require(self.peer.json("POST", &format!("{path}/ready"), &json!({}))?["state"] == "ready")?;
        Ok(json!({"bytes":page.len(),"sha256":digest}))
    }
}
