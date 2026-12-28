//! 作品の一覧・表紙・見本と、画面の設定 (ADR 0020、CONTRACTS §15)。作品のフォルダには書かない (INV-017)。

use crate::service::{About, PreviewItem, PreviewRequest, visible, world_matrix};
use crate::store::{Edit, Snapshot, Store, sha256, valid_id, write_atomic};
use crate::world::{Quality, WorldOp, WorldRequest};
use crate::{Kai, KaiError, Result, process, time};
use kai_geom::{Material, Primitive, Transform};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

const COVERS: &str = ".covers";
const SETTINGS: &str = ".settings.json";
/// 表紙の大きさ (px)
const COVER: (u32, u32) = (512, 320);
/// 覚えておく、置き場の外の作品の数
const RECENT: usize = 12;

/// 画面の設定。作品の中身には関わらない。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub format: String,
    pub version: u32,
    /// 文字と部品の大きさ (1 が標準)
    pub scale: f32,
    pub grid: bool,
    pub quality: Quality,
    /// 置き場の外で開いた作品。新しい順
    pub recent: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { format: "kai.settings".into(), version: 1, scale: 1.0, grid: true, quality: Quality::Standard, recent: vec![] }
    }
}

pub const SCALES: std::ops::RangeInclusive<f32> = 0.8..=1.6;

/// 一覧に出す 1 行。
pub fn summary(name: &str, store: &Store, s: &Snapshot) -> Value {
    // 世界だけを直した作品でも、最後に触った時刻が出るようにする
    let worlds = s.project.worlds.iter().filter_map(|w| store.load_world(&s.project, &w.id).ok()).map(|(_, w, _)| w.created_at);
    let updated = worlds.chain([s.state.created_at.clone()]).max();
    json!({"project": name, "id": s.project.id, "generation": s.project.generation, "nodes": s.state.nodes.len(),
        "models": s.state.assets.len(), "worlds": s.project.worlds.len(), "updated_at": updated})
}

#[derive(Deserialize)]
struct Sample {
    house: Vec<Piece>,
    trees: Vec<Piece>,
    world: SampleWorld,
}

#[derive(Deserialize)]
struct Piece {
    key: String,
    name: String,
    primitive: Primitive,
    #[serde(default)]
    material: Material,
    location: [f32; 3],
    #[serde(default)]
    rotation_deg: [f32; 3],
}

#[derive(Deserialize)]
struct SampleWorld {
    name: String,
    place: Value,
    operations: Vec<Value>,
}

impl Kai {
    /// 山小屋と雪の峠の入った作品を作る。界の生成器だけを使い、普通の作品として直せる。
    pub fn create_sample(&self, name: &str) -> Result<Store> {
        let s: Sample = serde_json::from_str(include_str!("../assets/sample.json")).expect("同梱の見本");
        let store = self.create_project(name)?;
        let edit = |label: &str| Edit { label: label.into(), origin: self.origin.into(), ..Default::default() };
        let mut ids = HashMap::new();
        for p in s.house.iter().chain(&s.trees) {
            let mut t = Transform { translation: p.location, ..Default::default() };
            t.set_euler_deg(p.rotation_deg);
            let recipe = crate::model::Recipe { primitive: p.primitive, material: p.material.clone() };
            let made = self.create_primitive(&store, &edit(&format!("{}を追加", p.name)), &p.name, recipe, t, About::note("見本"))?;
            ids.insert(format!("${}", p.key), made.asset_id);
        }
        let fill = |mut v: Value| -> Result<WorldOp> {
            if let Some(id) = v["asset_id"].as_str().and_then(|k| ids.get(k)).cloned() {
                v["asset_id"] = id.into();
            }
            serde_json::from_value(v).map_err(|e| KaiError::new("internal", format!("見本の操作が正しくありません: {e}")))
        };
        let world = self.create_world(&store, &edit("世界を作成"), &s.world.name)?.world_id;
        let mut ops = s.world.operations.into_iter().map(fill).collect::<Result<Vec<_>>>()?;
        // 土台だけを地面に載せ、残りは土台の子にして、組んだ形のまま動くようにする
        let base = &s.house[0];
        ops.insert(
            0,
            fill(json!({"op": "place", "asset_id": format!("${}", base.key), "name": "山小屋", "location": s.world.place["location"],
                "rotation_deg": s.world.place["rotation_deg"], "snap": "ground"}))?,
        );
        let root = self.edit_world(&store, &edit("雪の峠を作る"), &world, &ops)?.ids[0].clone();
        let parts = s.house[1..].iter().map(|p| {
            let at: Vec<f32> = p.location.iter().zip(base.location).map(|(a, b)| a - b).collect();
            fill(json!({"op": "place", "asset_id": format!("${}", p.key), "name": p.name, "location": at, "rotation_deg": p.rotation_deg, "parent": root}))
        });
        self.edit_world(&store, &edit("山小屋を組み立てる"), &world, &parts.collect::<Result<Vec<_>>>()?)?;
        Ok(store)
    }

    /// ホームに並べる作品。置き場の中と、覚えてある外のもの。最後に触った順で、開けないものは後ろ。
    pub fn list_works(&self, s: &Settings) -> Result<Vec<Value>> {
        let mut all = self.list_projects()?;
        // 場所ごと無くなったものは出さない。つながっていないドライブかもしれないので、記録は消さない
        for p in s.recent.iter().filter(|p| p.join("project.json").is_file()) {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut w = match Store::open(p).and_then(|store| Ok((store.load()?, store))) {
                Ok((snap, store)) => summary(&name, &store, &snap),
                Err(e) => json!({"project": name, "error": e}),
            };
            w["path"] = p.to_string_lossy().into();
            all.push(w);
        }
        all.sort_by(|a, b| b["updated_at"].as_str().cmp(&a["updated_at"].as_str()));
        Ok(all)
    }

    /// 一覧に出す表紙 (PNG)。描いたものは置き場に覚え、中身が同じ間は描き直さない。何も置いていなければ None。
    pub fn work_cover(&self, store: &Store) -> Result<Option<Vec<u8>>> {
        let snap = store.load()?;
        let p = &snap.project;
        if !valid_id(&p.id, "prj") {
            return Err(KaiError::corrupt("作品の ID の形式が不正です"));
        }
        let mark =
            std::iter::once(&p.head).chain(p.worlds.iter().map(|w| &w.head)).map(|h| h.sha256.as_str()).collect::<Vec<_>>().join("-");
        let dir = self.workspace.join(COVERS);
        let file = dir.join(format!("{}-{}.png", p.id, &sha256(mark.as_bytes())[..16]));
        if let Ok(png) = fs::read(&file) {
            return Ok(Some(png));
        }
        let Some(png) = self.draw_cover(store, &snap)? else { return Ok(None) };
        // 覚えられなくても、表紙は出せる
        if fs::create_dir_all(&dir).is_ok() {
            for old in fs::read_dir(&dir).into_iter().flatten().flatten() {
                if old.file_name().to_string_lossy().starts_with(&format!("{}-", p.id)) {
                    let _ = fs::remove_file(old.path());
                }
            }
            let _ = write_atomic(&file, &png);
        }
        Ok(Some(png))
    }

    fn draw_cover(&self, store: &Store, snap: &Snapshot) -> Result<Option<Vec<u8>>> {
        let r = self.renderer.as_ref().ok_or_else(|| KaiError::new("unsupported", "この起動方法では表紙を描けません"))?;
        let (width, height) = COVER;
        if let Some(w) = snap.project.worlds.first() {
            let (_, s, _) = store.load_world(&snap.project, &w.id)?;
            if let Ok(c) = s.camera(None) {
                let frame = self.frame(store, &s, None)?;
                let view = c.view(None, s.environment.exposure_ev);
                return Ok(Some(
                    r.render_world(&WorldRequest { frame: &frame, view, width, height, quality: Quality::Standard, linear: false })?.png,
                ));
            }
        }
        let nodes = &snap.state.nodes;
        let mut items = Vec::new();
        for n in nodes.iter().filter(|n| visible(nodes, n)) {
            if let Some(a) = n.asset.as_ref().and_then(|id| snap.state.assets.iter().find(|a| a.id == *id)) {
                items.push(PreviewItem {
                    model: self.model(store, &store.revision(&a.current)?)?,
                    world: world_matrix(nodes, &n.id, None),
                    material: n.material.clone(),
                });
            }
        }
        if items.is_empty() {
            return Ok(None);
        }
        r.render(&PreviewRequest { items, width, height, yaw_deg: 35.0, pitch_deg: 18.0, wireframe: false }).map(Some)
    }

    /// 画面の設定と、読めなかったときの理由。
    pub fn settings(&self) -> (Settings, Option<KaiError>) {
        let Ok(bytes) = fs::read(self.workspace.join(SETTINGS)) else { return Default::default() };
        match serde_json::from_slice::<Settings>(&bytes) {
            Ok(mut s) if s.format == "kai.settings" => {
                s.scale = if s.scale.is_finite() { s.scale.clamp(*SCALES.start(), *SCALES.end()) } else { 1.0 };
                (s, None)
            }
            _ => (Settings::default(), Some(KaiError::corrupt("画面の設定を読めないため、初めの値で始めました。作品には影響しません"))),
        }
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        self.ready_workspace()?;
        write_atomic(&self.workspace.join(SETTINGS), &serde_json::to_vec_pretty(s).expect("設定"))
    }

    /// 置き場の外で開いた作品を覚える。置き場の中のものは一覧に出るので、覚えない。
    pub fn remember(&self, s: &mut Settings, store: &Store) {
        let root = store.root().to_path_buf();
        let inside = |a: &std::path::Path| a.parent().and_then(|p| p.canonicalize().ok()) == self.workspace.canonicalize().ok();
        if inside(&root) {
            return;
        }
        s.recent.retain(|p| *p != root);
        s.recent.insert(0, root);
        s.recent.truncate(RECENT);
    }

    /// 作品の中のファイルがあるフォルダを、エクスプローラーで開く。
    pub fn show_file(&self, store: &Store, rel: &str) -> Result<()> {
        let path = store.path(rel)?;
        let dir = path.parent().filter(|d| d.is_dir()).ok_or_else(|| KaiError::not_found(format!("{rel} がありません")))?;
        process::explore(dir)
    }

    /// 一覧の 1 行が指すフォルダ。複製した作品は ID が同じなので、作品はこれで見分ける。
    pub fn work_path(&self, w: &Value) -> PathBuf {
        w["path"].as_str().map_or_else(|| self.workspace.join(w["project"].as_str().unwrap_or("")), PathBuf::from)
    }

    /// 一覧の 1 行が、開いている作品か。
    pub fn is_open(&self, w: &Value, store: &Store) -> bool {
        self.work_path(w).canonicalize().is_ok_and(|p| store.root().canonicalize().is_ok_and(|r| r == p))
    }

    /// 重ならない作品の名前。
    pub fn free_name(&self, base: &str) -> String {
        let base: String = base.trim().chars().take(70).collect();
        let base = if crate::paths::check_name(&base).is_ok() { base } else { format!("作品 {}", &time::now()[..10]) };
        let mut names = std::iter::once(base.clone()).chain((2..).map(|i| format!("{base} {i}")));
        names.find(|n| !self.workspace.join(n).exists()).expect("尽きない")
    }
}
