//! 界の操作の本体。UI・CLI・MCP はすべてここを通る (INV-009)。

use crate::aero::{self, AeroParams, FlowSolver};
use crate::blender::{self, EditSpec, Install, PartSpec, Report};
use crate::job::{Job, JobStatus, Owner};
use crate::model::*;
use crate::review::{self, Review};
use crate::solidcraft;
use crate::store::{Edit, RevisionDraft, Store, build_recipe, lock_file, new_id};
use crate::{KaiError, Result, paths, process, time};
use glam::Mat4;
use kai_geom::glb::{self, ExportNode};
use kai_geom::{Bounds, Check, Keyframe, Material, Measurement, Model, Transform, measure, validate};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

const GENERATE_TIMEOUT: Duration = Duration::from_secs(300);
pub(crate) const RENDER_TIMEOUT: Duration = Duration::from_secs(900);
const MODEL_CACHE: usize = 64;

/// 見つけた外部エンジン
type Slot = Arc<Mutex<Option<Result<Install>>>>;

/// 読み込み済みの形状。古いものから捨てる
type ModelCache = Vec<(String, Arc<Model>)>;

pub struct PreviewItem {
    pub model: Arc<Model>,
    pub world: Mat4,
    pub material: Option<Material>,
}

pub struct PreviewRequest {
    pub items: Vec<PreviewItem>,
    pub width: u32,
    pub height: u32,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub wireframe: bool,
}

/// 画面なしの描画。GPU を知らないコアへ外から渡す。
pub trait PreviewRenderer: Send + Sync {
    /// PNG を返す
    fn render(&self, req: &PreviewRequest) -> Result<Vec<u8>>;
    /// 同じ版を同じ縮尺で 2 × 2 の正投影にする。角度は水平・仰角 (度)、左上から行順。
    fn four_views(&self, _: &Model, _: u32, _: [[f32; 2]; 4], _: bool) -> Result<Vec<u8>> {
        Err(KaiError::new("unsupported", "この起動方法では四方向の画像を描けません"))
    }
    /// 世界を描く
    fn render_world(&self, req: &crate::world::WorldRequest) -> Result<crate::world::WorldImage>;
    /// 場所ごとに、全周の 6 面と平らな 1 枚を描く。描けなかったものがあれば断る
    fn panorama(&self, _: &crate::window::PanoramaRequest) -> Result<Vec<crate::window::Panorama>> {
        Err(KaiError::new("unsupported", "この起動方法では、全周を描けません"))
    }
    /// 続けて描く。1 枚ごとに、映り込みと日陰の光をそろえてから描く (契約 §20)
    fn sequence(&self, _: crate::movie::Sequence) -> Result<()> {
        Err(KaiError::new("unsupported", "この起動方法では、動画を描けません"))
    }
    /// 描画に使っている WGSL。スマホの画面でも同じものを使う
    fn shader(&self) -> &'static str;
}

#[derive(Clone)]
pub struct Kai {
    pub workspace: PathBuf,
    /// ui / mcp / cli
    pub origin: &'static str,
    pub(crate) renderer: Option<Arc<dyn PreviewRenderer>>,
    flow: Option<Arc<dyn FlowSolver>>,
    pub(crate) link: Option<Arc<dyn crate::relay::Link>>,
    blender: Slot,
    solidcraft: Slot,
    heavy_lock: PathBuf,
    models: Arc<Mutex<ModelCache>>,
    /// 世界のための重い前計算 (地形・散布・空)
    pub(crate) derived: crate::world::Derived,
    threads: Arc<Mutex<Vec<JoinHandle<()>>>>,
    pub(crate) stopping: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Default)]
pub struct NodePatch {
    pub name: Option<String>,
    pub transform: Option<Transform>,
    /// Some(None) で差し替えをやめる
    pub material: Option<Option<Material>>,
    pub visible: Option<bool>,
    /// Some(None) で最上位へ
    pub parent: Option<Option<String>>,
    pub keyframes: Option<Vec<Keyframe>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Created {
    pub asset_id: String,
    pub revision_id: String,
    pub node_id: Option<String>,
    /// このモデルを表示しているノード。修正版では、すべて新しい版に切り替わる
    #[serde(default)]
    pub node_ids: Vec<String>,
    pub generation: u64,
    /// 見えている版をこの結果に切り替えたか
    pub activated: bool,
}

/// 変更の説明と、人や AI が書いた依頼文。履歴に残る。
#[derive(Debug, Clone, Default)]
pub struct About {
    pub note: String,
    pub prompt: Option<String>,
}

impl About {
    pub fn note(note: &str) -> Self {
        Self { note: note.into(), prompt: None }
    }
}

/// 界のエンジンで描く画像の条件。
#[derive(Debug, Clone, Copy)]
pub struct Shot {
    pub width: u32,
    pub height: u32,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub wireframe: bool,
}

#[derive(Debug, Clone, Default)]
pub struct JobOptions {
    pub request_id: Option<String>,
    pub retry_of: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenerateParams {
    /// 新しいモデルの名前。既存モデルの修正版なら省ける
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub asset_id: Option<String>,
    /// 既存モデルの部品への修正。asset_id と一緒に使う
    #[serde(default)]
    pub edits: Vec<EditSpec>,
    #[serde(default)]
    pub parts: Vec<PartSpec>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderParams {
    pub revision_id: String,
    #[serde(default = "w")]
    pub width: u32,
    #[serde(default = "h")]
    pub height: u32,
    #[serde(default = "samples")]
    pub samples: u32,
    #[serde(default = "yaw")]
    pub yaw_deg: f32,
    #[serde(default = "pitch")]
    pub pitch_deg: f32,
}
/// スマホのレビュー用 HTML の中身。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewParams {
    /// 見せる版。1 つか 2 つ
    pub revision_ids: Vec<String>,
    /// Cycles で全周を撮る枚数。0 なら撮らず、Blender が無くても書き出せる
    #[serde(default = "frames")]
    pub frames: u32,
    #[serde(default = "phone_w")]
    pub width: u32,
    #[serde(default = "phone_h")]
    pub height: u32,
    #[serde(default = "samples")]
    pub samples: u32,
    #[serde(default = "turn_pitch")]
    pub pitch_deg: f32,
}
fn frames() -> u32 {
    36
}
// iPhone 18 Pro の画面幅 (1206 px)。操作の列を除いた見え方より少し縦長にして、画面に合わせて切れるのを上下の余白だけにする
fn phone_w() -> u32 {
    1206
}
fn phone_h() -> u32 {
    1800
}
fn turn_pitch() -> f32 {
    18.0
}

fn w() -> u32 {
    960
}
fn h() -> u32 {
    540
}
fn samples() -> u32 {
    64
}
pub fn yaw() -> f32 {
    35.0
}
pub fn pitch() -> f32 {
    25.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportParams {
    /// プロジェクトの中の相対パス
    pub path: String,
    /// GLB に添える、編集できる原本 (CAD のファイルなど)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// GLB に添える STEP
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solid_path: Option<String>,
    /// 作ったソフトの名前と版
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_with: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub asset_id: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

pub enum Imported {
    Done(Created),
    Job(Box<Job>),
}

/// 新しいリビジョンの中身。どのエンジンの結果も同じ道で登録する。
pub(crate) struct Incoming {
    pub(crate) asset_id: Option<String>,
    pub(crate) base_revision: Option<String>,
    pub(crate) name: String,
    pub(crate) note: String,
    pub(crate) provenance: Provenance,
    pub(crate) recipe: Option<Recipe>,
    pub(crate) files: Vec<(FileRole, String, PathBuf)>,
    pub(crate) model: Model,
    pub(crate) solid: Option<SolidMeasurement>,
    pub(crate) checks: Vec<Check>,
    pub(crate) warnings: Vec<String>,
    pub(crate) transform: Transform,
}

pub use crate::relocate::default_workspace;

impl Kai {
    pub fn new(workspace: PathBuf, origin: &'static str) -> Self {
        Self {
            workspace,
            origin,
            renderer: None,
            flow: None,
            link: None,
            blender: Arc::default(),
            solidcraft: Arc::default(),
            heavy_lock: std::env::temp_dir().join("kai-heavy-job.lock"),
            models: Arc::default(),
            derived: Default::default(),
            threads: Arc::default(),
            stopping: Arc::default(),
        }
    }

    pub fn with_renderer(mut self, r: Arc<dyn PreviewRenderer>) -> Self {
        self.renderer = Some(r);
        self
    }

    /// 気流を解くもの。渡さなければ、空力の比較は使えない (ADR 0015)。
    pub fn with_flow(mut self, f: Arc<dyn FlowSolver>) -> Self {
        self.flow = Some(f);
        self
    }

    /// スマホへの受け渡しに使う通信。渡さなければ、界は通信できない (ADR 0010)。
    pub fn with_link(mut self, l: Arc<dyn crate::relay::Link>) -> Self {
        self.link = Some(l);
        self
    }

    /// 使う Blender を固定する (テストと手動指定用)。
    pub fn with_blender(self, b: Result<Install>) -> Self {
        *self.blender.lock().unwrap() = Some(b);
        self
    }

    /// 重いジョブの順番待ちに使うファイル。通常は PC 全体で共有する。
    pub fn with_heavy_lock(mut self, p: PathBuf) -> Self {
        self.heavy_lock = p;
        self
    }

    /// 使う SolidCraft を固定する (テスト用)。
    pub fn with_solidcraft(self, b: Result<Install>) -> Self {
        *self.solidcraft.lock().unwrap() = Some(b);
        self
    }

    pub fn blender(&self) -> Result<Install> {
        Self::find(&self.blender, blender::detect)
    }

    pub fn solidcraft(&self) -> Result<Install> {
        Self::find(&self.solidcraft, solidcraft::detect)
    }

    fn find(slot: &Slot, detect: fn() -> Result<Install>) -> Result<Install> {
        let mut b = slot.lock().unwrap();
        // 見つからなかった結果は覚えない。あとから導入しても再起動なしで使える
        if !matches!(*b, Some(Ok(_))) && !matches!(&*b, Some(Err(e)) if e.code == "disabled") {
            *b = Some(detect());
        }
        b.clone().expect("set")
    }

    fn edit(&self, label: impl Into<String>, base: Option<u64>) -> Edit {
        Edit { label: label.into(), origin: self.origin.into(), base_generation: base, ..Default::default() }
    }

    /// 依頼 ID を持つ編集の付帯情報を作る。
    pub fn edit_with(&self, label: &str, base: Option<u64>, request_id: Option<String>, payload: String) -> Edit {
        Edit { request_id, payload, ..self.edit(label, base) }
    }

    // ---- プロジェクト ----

    pub fn create_project(&self, name: &str) -> Result<Store> {
        self.ready_workspace()?;
        Store::create(&self.workspace, name)
    }

    pub fn open_project(&self, name: &str) -> Result<Store> {
        if let Some(e) = self.workspace_problem() {
            return Err(e);
        }
        paths::check_name(name)?;
        Store::open(&paths::resolve(&self.workspace, name)?)
    }

    pub fn list_projects(&self) -> Result<Vec<Value>> {
        if let Some(e) = self.workspace_problem() {
            return Err(e);
        }
        let Ok(rd) = std::fs::read_dir(&self.workspace) else { return Ok(vec![]) };
        let mut out = Vec::new();
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !e.path().join("project.json").is_file() {
                continue;
            }
            out.push(match self.open_project(&name).and_then(|s| Ok((s.load()?, s))) {
                Ok((snap, store)) => crate::library::summary(&name, &store, &snap),
                Err(e) => json!({"project": name, "error": e}),
            });
        }
        out.sort_by_key(|v| v["project"].as_str().unwrap_or("").to_string());
        Ok(out)
    }

    // ---- 形状 ----

    pub fn model(&self, store: &Store, rev: &Revision) -> Result<Arc<Model>> {
        if let Some((_, m)) = self.models.lock().unwrap().iter().find(|(id, _)| *id == rev.id) {
            return Ok(m.clone());
        }
        let m = Arc::new(store.load_model(rev)?);
        let mut c = self.models.lock().unwrap();
        c.push((rev.id.clone(), m.clone()));
        if c.len() > MODEL_CACHE {
            c.remove(0);
        }
        Ok(m)
    }

    pub fn create_primitive(
        &self,
        store: &Store,
        edit: &Edit,
        name: &str,
        recipe: Recipe,
        transform: Transform,
        about: About,
    ) -> Result<Created> {
        self.register(store, edit, recipe_incoming(None, None, name, recipe, about, transform)?)
    }

    /// 適用済みの依頼の再送なら、そのときの結果を返す。対象が今もあるかを調べる前に呼ぶ (INV-004)。
    pub fn replayed<T: serde::de::DeserializeOwned>(&self, store: &Store, edit: &Edit) -> Result<Option<T>> {
        if edit.request_id.is_none() {
            return Ok(None);
        }
        store.begin()?.replay(edit)
    }

    /// 基本形状の寸法や材質を変えた新しいリビジョンを作る。元の版は残る。
    pub fn revise_primitive(&self, store: &Store, edit: &Edit, asset_id: &str, recipe: Recipe, about: About) -> Result<Created> {
        if let Some(done) = self.replayed(store, edit)? {
            return Ok(done);
        }
        let snap = store.load()?;
        let asset = find_asset(&snap.state, asset_id)?;
        if store.revision(&asset.current)?.recipe.is_none() {
            return Err(KaiError::invalid(
                "界の基本形状ではありません。Blender で作ったモデルは blender_generate の edits で修正してください",
            ));
        }
        self.register(
            store,
            edit,
            recipe_incoming(Some(asset_id.into()), Some(asset.current.clone()), &asset.name, recipe, about, Transform::default())?,
        )
    }

    /// すべてのエンジン共通の登録。リビジョンを公開してから、シーンを 1 回で差し替える。
    pub(crate) fn register(&self, store: &Store, edit: &Edit, inc: Incoming) -> Result<Created> {
        self.register_on(store, edit, inc, None)
    }

    /// 配置先の版の照合も、モデルの公開も同じトランザクションで行う。
    pub(crate) fn register_on(&self, store: &Store, edit: &Edit, inc: Incoming, source: Option<(&str, &str)>) -> Result<Created> {
        let mut tx = store.begin()?;
        if let Some(done) = tx.replay::<Created>(edit)? {
            return Ok(done);
        }
        tx.check_base(edit.base_generation)?;
        if inc.name.trim().is_empty() || inc.name.chars().count() > 80 {
            return Err(KaiError::invalid("名前は 1〜80 文字で指定してください"));
        }
        inc.transform.check()?;
        let measurement = measure(&inc.model);
        let mut checks = validate(&measurement);
        checks.extend(inc.checks);
        let mut warnings = inc.warnings;
        for w in &inc.model.warnings {
            if !warnings.contains(w) {
                warnings.push(w.clone());
            }
        }
        let asset_id = inc.asset_id.clone().unwrap_or_else(|| new_id("ast"));
        // 待っている間に別の版へ替わっていたら、結果は残すが見えている版は替えない (INV-003)
        let current = tx.snap.state.assets.iter().find(|a| a.id == asset_id).map(|a| a.current.clone());
        let activated = inc.asset_id.is_none() || (current.is_some() && current == inc.base_revision);
        if !activated {
            warnings.push("作成中にモデルが変更されたため、表示は切り替えていません。版の一覧から選べます".into());
        }
        if inc.recipe.as_ref().is_some_and(|r| r.primitive.is_natural()) || measurement.materials.iter().any(crate::store::newer_material) {
            tx.need_format_2();
        }
        let rev = tx.publish_revision(RevisionDraft {
            asset_id: asset_id.clone(),
            parent: inc.base_revision,
            note: inc.note,
            provenance: inc.provenance,
            recipe: inc.recipe,
            files: inc.files,
            measurement,
            solid: inc.solid,
            checks,
            warnings,
        })?;
        let (mut assets, mut nodes) = (tx.snap.state.assets.clone(), tx.snap.state.nodes.clone());
        let mut node_id = None;
        if inc.asset_id.is_none() {
            assets.push(Asset { id: asset_id.clone(), name: inc.name.clone(), current: rev.id.clone() });
            let id = new_id("nod");
            let parent = source.and_then(|(asset_id, rev)| {
                assets.iter().find(|a| a.id == asset_id && a.current == rev)?;
                nodes.iter().find(|n| n.asset.as_deref() == Some(asset_id)).map(|n| n.id.clone())
            });
            nodes.push(Node {
                id: id.clone(),
                name: inc.name,
                parent,
                asset: Some(asset_id.clone()),
                revision: None,
                transform: inc.transform,
                material: None,
                materials: vec![],
                visible: true,
                keyframes: vec![],
            });
            node_id = Some(id);
        } else if activated && let Some(a) = assets.iter_mut().find(|a| a.id == asset_id) {
            a.current = rev.id.clone();
        }
        let node_ids = nodes.iter().filter(|n| n.asset.as_ref() == Some(&asset_id)).map(|n| n.id.clone()).collect();
        let made = Created { asset_id, revision_id: rev.id, node_id, node_ids, generation: tx.snap.project.generation + 1, activated };
        tx.commit(edit, assets, nodes, &made)?;
        Ok(made)
    }

    // ---- シーン ----

    fn change(&self, store: &Store, edit: &Edit, f: impl FnOnce(&mut Vec<Asset>, &mut Vec<Node>) -> Result<()>) -> Result<u64> {
        let tx = store.begin()?;
        if let Some(done) = tx.replay::<u64>(edit)? {
            return Ok(done);
        }
        tx.check_base(edit.base_generation)?;
        let (mut assets, mut nodes) = (tx.snap.state.assets.clone(), tx.snap.state.nodes.clone());
        f(&mut assets, &mut nodes)?;
        let g = tx.snap.project.generation + 1;
        tx.commit(edit, assets, nodes, &g)?;
        Ok(g)
    }

    pub fn update_node(&self, store: &Store, edit: &Edit, id: &str, p: NodePatch) -> Result<u64> {
        self.change(store, edit, |_, nodes| {
            if let Some(Some(parent)) = &p.parent {
                let mut cur = Some(parent.clone());
                while let Some(c) = cur {
                    if c == id {
                        return Err(KaiError::invalid("自分の子孫を親にはできません"));
                    }
                    cur = find_node(nodes, &c)?.parent.clone();
                }
            }
            let n = nodes.iter_mut().find(|n| n.id == id).ok_or_else(|| KaiError::not_found(format!("配置 {id} がありません")))?;
            if let Some(v) = p.name {
                if v.trim().is_empty() || v.chars().count() > 80 {
                    return Err(KaiError::invalid("名前は 1〜80 文字で指定してください"));
                }
                n.name = v;
            }
            if let Some(t) = p.transform {
                t.check()?;
                n.transform = t;
            }
            if let Some(m) = p.material {
                if let Some(m) = &m {
                    m.check()?;
                }
                n.material = m;
            }
            if let Some(v) = p.visible {
                n.visible = v;
            }
            if let Some(v) = p.parent {
                n.parent = v;
            }
            if let Some(mut k) = p.keyframes {
                if k.len() > 10_000 {
                    return Err(KaiError::new("limit_exceeded", "キーフレームが多すぎます"));
                }
                for f in &k {
                    f.transform.check()?;
                    if !(0.0..=86_400.0).contains(&f.time) {
                        return Err(KaiError::invalid("キーフレームの時刻が不正です"));
                    }
                }
                k.sort_by(|a, b| a.time.total_cmp(&b.time));
                k.dedup_by(|b, a| {
                    let same = a.time == b.time;
                    if same {
                        *a = *b;
                    }
                    same
                });
                n.keyframes = k;
            }
            Ok(())
        })
    }

    /// シーンから外す。モデルとリビジョンは消えず、Undo や再配置で戻せる。
    pub fn remove_node(&self, store: &Store, edit: &Edit, id: &str) -> Result<u64> {
        self.change(store, edit, |_, nodes| {
            let parent = find_node(nodes, id)?.parent.clone();
            nodes.retain(|n| n.id != id);
            for n in nodes.iter_mut().filter(|n| n.parent.as_deref() == Some(id)) {
                n.parent = parent.clone();
            }
            Ok(())
        })
    }

    pub fn place_asset(&self, store: &Store, edit: &Edit, asset_id: &str, transform: Transform) -> Result<u64> {
        transform.check()?;
        self.change(store, edit, |assets, nodes| {
            let a = assets.iter().find(|a| a.id == asset_id).ok_or_else(|| KaiError::not_found("モデルがありません"))?;
            nodes.push(Node {
                id: new_id("nod"),
                name: a.name.clone(),
                parent: None,
                asset: Some(a.id.clone()),
                revision: None,
                transform,
                material: None,
                materials: vec![],
                visible: true,
                keyframes: vec![],
            });
            Ok(())
        })
    }

    pub fn set_current(&self, store: &Store, edit: &Edit, asset_id: &str, revision_id: &str) -> Result<u64> {
        let rev = store.revision(revision_id)?;
        if rev.asset_id != asset_id {
            return Err(KaiError::invalid("このモデルの版ではありません"));
        }
        self.change(store, edit, |assets, _| {
            assets.iter_mut().find(|a| a.id == asset_id).ok_or_else(|| KaiError::not_found("モデルがありません"))?.current = rev.id.clone();
            Ok(())
        })
    }

    pub fn undo(&self, store: &Store, base: Option<u64>) -> Result<u64> {
        let tx = store.begin()?;
        tx.check_base(base)?;
        Ok(tx.undo()?.project.generation)
    }

    pub fn redo(&self, store: &Store, base: Option<u64>) -> Result<u64> {
        let tx = store.begin()?;
        tx.check_base(base)?;
        Ok(tx.redo()?.project.generation)
    }

    pub fn compare(&self, store: &Store, a: &str, b: &str) -> Result<Value> {
        let (ra, rb) = (store.revision(a)?, store.revision(b)?);
        let (x, y) = (&ra.measurement, &rb.measurement);
        let pct = |p: f64, q: f64| (p != 0.0).then(|| (q - p) / p * 100.0);
        Ok(json!({
            "a": rev_summary(&ra), "b": rev_summary(&rb),
            "size_difference_m": (0..3).map(|i| y.size[i] - x.size[i]).collect::<Vec<_>>(),
            "triangles_difference": y.triangles as i64 - x.triangles as i64,
            "area_change_percent": pct(x.area, y.area),
            "volume_change_percent": x.volume.zip(y.volume).and_then(|(p, q)| pct(p, q)),
            "materials_changed": !kai_geom::measure::same_materials(&x.materials, &y.materials),
        }))
    }

    /// 界の計測をやり直し、保存した値と比べる。
    pub fn inspect_revision(&self, store: &Store, id: &str) -> Result<Value> {
        let rev = store.revision(id)?;
        // 覚えている形状ではなく、保存してあるファイルを照合して読み直す。壊れていれば、ここで失敗する (INV-008)
        for f in &rev.files {
            store.revision_file(&rev, f.role)?;
        }
        let model = store.load_model(&rev)?;
        let now = measure(&model);
        let same = same_measurement(&now, &rev.measurement);
        Ok(json!({
            "revision": rev,
            "parts": model.parts.iter().take(500).map(|p| json!({"name": p.name, "object": p.object_name(), "parent": p.parent, "triangles": p.mesh.triangle_count(), "material": p.material.name})).collect::<Vec<_>>(),
            "remeasured": now,
            "matches_record": same,
        }))
    }

    pub fn inspect_scene(&self, store: &Store) -> Result<Value> {
        let snap = store.load()?;
        let mut nodes = Vec::new();
        for n in &snap.state.nodes {
            let world = world_matrix(&snap.state.nodes, &n.id, None);
            let mut v = json!({"node_id": n.id, "name": n.name, "parent": n.parent, "asset_id": n.asset, "visible": n.visible,
                "location": n.transform.translation, "rotation_deg": n.transform.euler_deg(), "scale": n.transform.scale,
                "material_override": n.material, "keyframes": n.keyframes});
            if let Some(a) = n.asset.as_ref().and_then(|id| snap.state.assets.iter().find(|a| a.id == *id)) {
                match store.revision(&a.current).and_then(|r| Ok((self.model(store, &r)?, r))) {
                    Ok((m, r)) => {
                        let b = kai_geom::measure::model_bounds(&m, world);
                        v["revision"] = rev_summary(&r);
                        v["world_bounds"] = json!(b);
                        v["world_size"] = json!(b.map(|b| b.size()));
                    }
                    Err(e) => v["error"] = json!(e),
                }
            }
            nodes.push(v);
        }
        Ok(json!({
            "project": snap.project.name, "generation": snap.project.generation, "units": snap.project.units, "axes": snap.project.axes,
            "last_edit": {"label": snap.state.label, "origin": snap.state.origin, "at": snap.state.created_at},
            "can_undo": snap.state.parent.is_some(), "can_redo": !snap.project.redo.is_empty(),
            "assets": snap.state.assets, "finals": self.finals(store)?, "nodes": nodes, "warnings": snap.warnings,
        }))
    }

    // ---- 書き出し・プレビュー ----

    /// 既にあるファイルは上書きしない。
    pub(crate) fn write_new(&self, store: &Store, dir: &str, name: &str, bytes: &[u8]) -> Result<String> {
        paths::check_name(name)?;
        let rel = format!("{dir}/{name}");
        let path = store.path(&rel)?;
        if path.exists() {
            return Err(KaiError::new("already_exists", format!("{rel} は既にあります。別の名前を指定してください")));
        }
        let tmp = path.with_file_name(format!(".{}.tmp", uuid::Uuid::new_v4().simple()));
        std::fs::write(&tmp, bytes)?;
        // ハードリンクの作成は既存のファイルがあると必ず失敗するので、確認後に割り込まれても上書きしない
        let linked = std::fs::hard_link(&tmp, &path);
        let _ = std::fs::remove_file(&tmp);
        linked?;
        Ok(rel)
    }

    pub fn export_scene(&self, store: &Store, file: &str) -> Result<Value> {
        let snap = store.load()?;
        let nodes = &snap.state.nodes;
        let mut models: Vec<Option<Model>> = Vec::new();
        let mut warnings = Vec::new();
        for n in nodes {
            models.push(match n.asset.as_ref().and_then(|id| snap.state.assets.iter().find(|a| a.id == *id)) {
                None => None,
                Some(a) => {
                    let rev = store.revision(&a.current)?;
                    warnings.extend(rev.warnings.iter().map(|w| format!("{}: {w}", n.name)));
                    let mut m = (*self.model(store, &rev)?).clone();
                    if let Some(mat) = &n.material {
                        m.parts.iter_mut().for_each(|p| p.material = mat.clone());
                    }
                    Some(m)
                }
            });
            if !n.keyframes.is_empty() {
                warnings.push(format!("{}: キーフレームは GLB に書き出しません", n.name));
            }
            if !n.visible {
                warnings.push(format!("{}: 非表示ですが書き出しに含めました", n.name));
            }
            if n.material.as_ref().is_some_and(|m| m.emissive.iter().any(|v| *v > 1.0)) {
                warnings.push(format!("{}: 発光の強さは 1 に丸めました", n.name));
            }
        }
        let out: Vec<ExportNode> = nodes
            .iter()
            .zip(&models)
            .map(|(n, m)| ExportNode {
                name: n.name.clone(),
                parent: n.parent.as_ref().and_then(|p| nodes.iter().position(|x| x.id == *p)),
                transform: n.transform,
                model: m.as_ref(),
            })
            .collect();
        let bytes = glb::write(&out)?;
        // 書いたものを読み直して、数と寸法が合うことを確かめる
        let back = measure(&glb::read(&bytes)?);
        let mut want: Option<Bounds> = None;
        for (n, m) in nodes.iter().zip(&models) {
            if let Some(b) = m.as_ref().and_then(|m| kai_geom::measure::model_bounds(m, world_matrix(nodes, &n.id, None))) {
                want = Some(Bounds::union(want, b));
            }
        }
        let check = Check::size("export.size", "書き出し後の寸法が一致", want.map(|b| b.size()).unwrap_or_default(), back.size);
        let path = self.write_new(store, "exports", file, &bytes)?;
        Ok(json!({"path": path, "bytes": bytes.len(), "triangles": back.triangles, "checks": [check], "warnings": warnings}))
    }

    pub fn export_revision(&self, store: &Store, id: &str, role: FileRole, file: &str) -> Result<Value> {
        let rev = store.revision(id)?;
        let bytes = if rev.recipe.is_some() && role == FileRole::Display {
            let m = store.load_model(&rev)?;
            glb::write(&[ExportNode { name: "model".into(), parent: None, transform: Transform::default(), model: Some(&m) }])?
        } else {
            std::fs::read(store.revision_file(&rev, role)?)?
        };
        let path = self.write_new(store, "exports", file, &bytes)?;
        Ok(json!({"path": path, "bytes": bytes.len(), "role": role, "warnings": rev.warnings}))
    }

    pub fn preview(&self, store: &Store, revision: Option<&str>, shot: Shot) -> Result<(Value, Vec<u8>)> {
        let r = self.renderer.as_ref().ok_or_else(|| KaiError::new("unsupported", "この起動方法ではプレビューを描けません"))?;
        let Shot { width, height, yaw_deg, pitch_deg, wireframe } = shot;
        if !(64..=2048).contains(&width) || !(64..=2048).contains(&height) || !yaw_deg.is_finite() || !(-89.0..=89.0).contains(&pitch_deg) {
            return Err(KaiError::invalid("画像は 64〜2048 px、見下ろす角度は ±89 度以内で指定してください"));
        }
        let mut items = Vec::new();
        if let Some(id) = revision {
            items.push(PreviewItem { model: self.model(store, &store.revision(id)?)?, world: Mat4::IDENTITY, material: None });
        } else {
            let snap = store.load()?;
            for n in snap.state.nodes.iter().filter(|n| visible(&snap.state.nodes, n)) {
                if let Some(a) = n.asset.as_ref().and_then(|id| snap.state.assets.iter().find(|a| a.id == *id)) {
                    items.push(PreviewItem {
                        model: self.model(store, &store.revision(&a.current)?)?,
                        world: world_matrix(&snap.state.nodes, &n.id, None),
                        material: n.material.clone(),
                    });
                }
            }
        }
        if items.is_empty() {
            return Err(KaiError::invalid("表示するものがありません"));
        }
        let png = r.render(&PreviewRequest { items, width, height, yaw_deg, pitch_deg, wireframe })?;
        let path = self.write_new(store, "derived", &format!("preview-{}.png", uuid::Uuid::new_v4().simple()), &png)?;
        Ok((json!({"path": path, "width": width, "height": height, "renderer": "kai"}), png))
    }

    /// 保存済みの版だけを使う。描き終わるまでファイルを作らない。
    pub fn preview_views(&self, store: &Store, revision: &str, side: u32, wireframe: bool) -> Result<(Value, Vec<u8>)> {
        if !(128..=1024).contains(&side) {
            return Err(KaiError::invalid("1 枠の辺は 128〜1024 px で指定してください"));
        }
        let r = self.renderer.as_ref().ok_or_else(|| KaiError::new("unsupported", "この起動方法では描けません"))?;
        let rev = store.revision(revision)?;
        if rev.id != revision {
            return Err(KaiError::corrupt("版の記録と指定された版 ID が一致しません"));
        }
        // 同じ ID の複製もある。別の作品で展開したモデルを使わず、保存先で照合する。
        let model = store.load_model(&rev)?;
        let angles = [[0.0, 0.0], [90.0, 0.0], [0.0, 90.0], [35.0, 25.0]];
        let png = r.four_views(&model, side, angles, wireframe)?;
        let path = self.write_new(store, "derived", &format!("views-{}.png", uuid::Uuid::new_v4().simple()), &png)?;
        Ok((
            json!({"path":path,"revision_id":revision,"width":side*2,"height":side*2,"wireframe":wireframe,
            "projection":"orthographic","views":[["front","right"],["top","oblique"]],"yaw_pitch_deg":angles,
            "size_m":rev.measurement.size,"verification":rev.status,"warnings":rev.warnings}),
            png,
        ))
    }

    // ---- 取り込み ----

    /// 界の外のファイルをプロジェクトの imports/ へ複製する。画面と CLI で人が選んだときだけ使う。
    pub fn copy_into_imports(&self, store: &Store, from: &Path) -> Result<String> {
        let name =
            from.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| KaiError::invalid("ファイルを指定してください"))?;
        paths::check_name(&name)?;
        if std::fs::metadata(from)?.len() > glb::MAX_BYTES as u64 {
            return Err(KaiError::new("limit_exceeded", "ファイルが大きすぎます (上限 512 MiB)"));
        }
        let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
        for i in 0..1000 {
            let rel = if i == 0 { format!("imports/{name}") } else { format!("imports/{stem}-{i}.{ext}") };
            let to = store.path(&rel)?;
            match std::fs::File::create_new(&to) {
                Ok(mut f) => {
                    std::io::copy(&mut std::fs::File::open(from)?, &mut f)?;
                    f.sync_all()?;
                    return Ok(rel);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err(KaiError::new("already_exists", "同じ名前のファイルが多すぎます"))
    }

    pub fn import(&self, store: &Store, edit: &Edit, p: ImportParams, opt: JobOptions) -> Result<Imported> {
        if let Some(done) = self.replayed(store, edit)? {
            return Ok(Imported::Done(done));
        }
        if let Some(job) = store.replay_job("blender", "import", &serde_json::to_value(&p).expect("json"), opt.request_id.as_deref())? {
            return Ok(Imported::Job(Box::new(job)));
        }
        let path = store.path(&p.path)?;
        let meta = std::fs::metadata(&path).map_err(|_| KaiError::not_found(format!("{} がありません", p.path)))?;
        if !meta.is_file() || meta.len() > glb::MAX_BYTES as u64 {
            return Err(KaiError::new("limit_exceeded", "ファイルではないか、大きすぎます (上限 512 MiB)"));
        }
        match path.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
            Some("glb") => {
                let base_revision =
                    p.asset_id.as_ref().map(|id| Ok::<_, KaiError>(find_asset(&store.load()?.state, id)?.current.clone())).transpose()?;
                let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let model = glb::read(&std::fs::read(&path)?)?;
                let mut files = vec![(FileRole::Display, "display.glb".to_string(), path)];
                let mut checks =
                    vec![Check::unverified("import.reference", "元の寸法との比較", "取り込んだファイルには比べる元の寸法がありません")];
                for (role, name, given) in [(FileRole::Source, "source", &p.source_path), (FileRole::Solid, "solid", &p.solid_path)] {
                    let Some(rel) = given else { continue };
                    let (from, ext) = companion(store, rel, role)?;
                    files.push((role, format!("{name}.{ext}"), from));
                }
                if files.len() > 1 {
                    checks.push(Check::unverified(
                        "import.companions",
                        "添えた原本・ソリッドと表示用メッシュが同じ形",
                        "界は原本と STEP の中身をまだ読めません",
                    ));
                }
                Ok(Imported::Done(self.register(
                    store,
                    edit,
                    Incoming {
                        asset_id: p.asset_id,
                        base_revision,
                        name: p.name.unwrap_or_else(|| file.trim_end_matches(".glb").chars().take(80).collect()),
                        note: p.note.unwrap_or_else(|| "GLB を取り込み".into()),
                        provenance: Provenance {
                            engine: "import".into(),
                            engine_version: p.made_with.clone().unwrap_or_else(|| "glTF 2.0".into()),
                            prompt: p.prompt,
                            params: json!({"path": p.path, "source_path": p.source_path, "solid_path": p.solid_path}),
                            job_id: None,
                            original_name: Some(file),
                        },
                        recipe: None,
                        files,
                        model,
                        solid: None,
                        checks,
                        warnings: vec![],
                        transform: Transform::default(),
                    },
                )?))
            }
            Some("blend") if p.source_path.is_some() || p.solid_path.is_some() => {
                Err(KaiError::invalid("source_path と solid_path は .glb と一緒に使ってください"))
            }
            Some("blend") => Ok(Imported::Job(Box::new(self.start_job(
                store,
                "blender",
                "import",
                serde_json::to_value(&p).expect("json"),
                p.asset_id.clone(),
                opt,
            )?))),
            _ => Err(KaiError::new("unsupported", "取り込めるのは .glb と .blend です")),
        }
    }

    // ---- ジョブ ----

    pub fn generate(&self, store: &Store, p: GenerateParams, opt: JobOptions) -> Result<Job> {
        if let Some(job) = store.replay_job("blender", "generate", &serde_json::to_value(&p).expect("json"), opt.request_id.as_deref())? {
            return Ok(job);
        }
        blender::check_parts(&p.parts, &p.edits)?;
        match &p.asset_id {
            None if p.parts.is_empty() || !p.edits.is_empty() => {
                return Err(KaiError::invalid("新しいモデルには parts が必要です。edits は asset_id と一緒に使ってください"));
            }
            None if p.name.as_deref().is_none_or(|n| n.trim().is_empty() || n.chars().count() > 80) => {
                return Err(KaiError::invalid("新しいモデルには 80 文字以内の name が必要です"));
            }
            Some(_) if p.parts.is_empty() && p.edits.is_empty() => {
                return Err(KaiError::invalid("parts か edits のどちらかを指定してください"));
            }
            Some(id) if !p.edits.is_empty() => {
                let rev = store.revision(&find_asset(&store.load()?.state, id)?.current)?;
                if rev.file(FileRole::Source).is_none_or(|f| !f.name.ends_with(".blend")) {
                    return Err(KaiError::invalid(
                        "このモデルには .blend の原本が無いため、部品の修正 (edits) はできません。parts で作り直してください",
                    ));
                }
            }
            _ => {}
        }
        self.start_job(store, "blender", "generate", serde_json::to_value(&p).expect("json"), p.asset_id.clone(), opt)
    }

    pub fn render(&self, store: &Store, p: RenderParams, opt: JobOptions) -> Result<Job> {
        if !(64..=4096).contains(&p.width)
            || !(64..=4096).contains(&p.height)
            || !(1..=1024).contains(&p.samples)
            || !p.yaw_deg.is_finite()
            || !(-89.0..=89.0).contains(&p.pitch_deg)
        {
            return Err(KaiError::invalid("画像は 64〜4096 px、サンプルは 1〜1024、見下ろす角度は ±89 度以内で指定してください"));
        }
        store.revision(&p.revision_id)?;
        self.start_job(store, "blender", "render", serde_json::to_value(&p).expect("json"), None, opt)
    }

    /// Blender と同じ部品の指定を、SolidCraft で厳密なソリッドとして作る。
    pub fn generate_solid(&self, store: &Store, p: GenerateParams, opt: JobOptions) -> Result<Job> {
        if let Some(job) =
            store.replay_job("solidcraft", "generate", &serde_json::to_value(&p).expect("json"), opt.request_id.as_deref())?
        {
            return Ok(job);
        }
        if p.parts.is_empty() || !p.edits.is_empty() {
            return Err(KaiError::invalid("SolidCraft では parts を指定してください。部品の修正 (edits) には未対応です"));
        }
        if p.asset_id.is_none() && p.name.as_deref().is_none_or(|n| n.trim().is_empty() || n.chars().count() > 80) {
            return Err(KaiError::invalid("新しいモデルには 80 文字以内の name が必要です"));
        }
        blender::check_parts(&p.parts, &[])?;
        // できない指定は、ジョブを作る前に断る
        solidcraft::plan(&p.parts)?;
        self.start_job(store, "solidcraft", "generate", serde_json::to_value(&p).expect("json"), p.asset_id.clone(), opt)
    }

    /// 終わったジョブを同じ内容でもう一度。元の記録は残る。
    pub fn retry(&self, store: &Store, id: &str, request_id: Option<String>) -> Result<Job> {
        let old = store.job(id)?;
        if !old.status.is_done() {
            return Err(KaiError::new("busy", "まだ実行中です"));
        }
        if old.status == JobStatus::Succeeded {
            return Err(KaiError::invalid("成功した処理は再試行できません"));
        }
        // PC だけで描き直しても、頼んだ人には届かない。1 つの依頼で 2 枚描かない (INV-021)
        if old.kind == crate::asks::KIND {
            return Err(KaiError::invalid("スマホからの依頼は、スマホの「依頼」からやり直してください"));
        }
        let asset = old.params["asset_id"].as_str().map(String::from);
        self.start_job(store, &old.engine, &old.kind, old.params, asset, JobOptions { request_id, retry_of: Some(id.into()) })
    }

    /// スマホで見る HTML を書き出す。通信はしない。
    pub fn export_review(&self, store: &Store, p: ReviewParams, opt: JobOptions) -> Result<Job> {
        if let Some(job) = store.replay_job("blender", "review", &serde_json::to_value(&p).expect("json"), opt.request_id.as_deref())? {
            return Ok(job);
        }
        if self.renderer.is_none() {
            return Err(KaiError::new("unsupported", "この起動方法では書き出せません"));
        }
        if !(1..=2).contains(&p.revision_ids.len()) || p.revision_ids.first() == p.revision_ids.get(1) {
            return Err(KaiError::invalid("revision_ids には、違う版を 1 つか 2 つ指定してください"));
        }
        let size = 256..=2048;
        if p.frames > 72
            || p.frames == 1
            || !size.contains(&p.width)
            || !size.contains(&p.height)
            || !(1..=512).contains(&p.samples)
            || !(-80.0..=80.0).contains(&p.pitch_deg)
        {
            return Err(KaiError::invalid(
                "枚数は 0 か 2〜72、画像は 256〜2048 px、サンプルは 1〜512、見下ろす角度は ±80 度以内で指定してください",
            ));
        }
        for id in &p.revision_ids {
            store.revision(id)?;
        }
        // 撮影が無ければ Blender は要らない。再送と失敗の扱いを揃えるため、これもジョブとして記録する
        let engine = if p.frames == 0 { "kai" } else { "blender" };
        self.start_job(store, engine, "review", serde_json::to_value(&p).expect("json"), None, opt)
    }

    fn write_review(&self, store: &Store, p: &ReviewParams, frames: Vec<Vec<Vec<u8>>>) -> Result<Value> {
        let shader = self.renderer.as_ref().ok_or_else(|| KaiError::new("unsupported", "この起動方法では書き出せません"))?.shader();
        let revs = p.revision_ids.iter().map(|id| store.revision(id)).collect::<Result<Vec<_>>>()?;
        let models = revs.iter().map(|r| store.load_model(r)).collect::<Result<Vec<_>>>()?;
        let entries: Vec<_> = revs
            .iter()
            .zip(&models)
            .zip(frames)
            .map(|((revision, model), frames)| review::Entry { revision, model, frames, yaw_deg: yaw() })
            .collect();
        let name = store.load()?.project.name;
        let page = review::html(&name, &entries, shader)?;
        let path = self.write_new(store, "exports", &format!("review-{}.html", uuid::Uuid::new_v4().simple()), page.as_bytes())?;
        Ok(json!({"path": path, "bytes": page.len(), "sha256": crate::store::sha256(page.as_bytes()), "frames_per_revision": p.frames,
            "contains": "表示用の形状・材質・寸法・検証結果・版の説明・レンダリング画像。原本と依頼文は含まない",
            "next": "人に頼まれたときだけ届ける。review_share にこの処理の id を渡すか、非公開の場所に https で置く"}))
    }

    /// 全周の画像を撮ってから HTML にまとめる。
    fn run_review(&self, store: &Store, install: &Install, owner: &mut Owner, job: &Job, dir: &Path) -> Result<Value> {
        let p: ReviewParams = from_params(&job.params)?;
        let (cancel, stop, n) = (dir.join("cancel"), self.stopping.clone(), p.revision_ids.len());
        let mut all = Vec::new();
        for (k, id) in p.revision_ids.iter().enumerate() {
            let m = store.load_model(&store.revision(id)?)?;
            let node = ExportNode { name: "model".into(), parent: None, transform: Transform::default(), model: Some(&m) };
            std::fs::write(dir.join("base.glb"), glb::write(&[node])?)?;
            let request = json!({"mode": "render", "base": "base.glb", "width": p.width, "height": p.height, "samples": p.samples,
                "yaw_deg": yaw(), "pitch_deg": p.pitch_deg, "frames": p.frames});
            let step = |x: Option<f32>| x.map(|x| (k as f32 + x) / n as f32 * 0.95);
            blender::run_worker(
                install,
                dir,
                &request,
                RENDER_TIMEOUT,
                |x, m| owner.progress(step(x), m),
                || cancel.exists() || stop.load(Ordering::Relaxed),
            )?;
            let mut frames = Vec::new();
            for i in 0..p.frames {
                let f = dir.join(format!("frame-{i:03}.webp"));
                frames.push(std::fs::read(&f).map_err(|_| KaiError::new("engine_failed", "レンダリング画像が揃っていません"))?);
                let _ = std::fs::remove_file(&f);
            }
            all.push(frames);
        }
        self.write_review(store, &p, all)
    }

    /// スマホの返事を受け取る。版と形状の指紋が合うものだけを、作品とは別に残す。
    pub fn import_review(&self, store: &Store, text: &str) -> Result<Review> {
        let reply = review::parse(text)?;
        let rev = store.revision(&reply.revision_id).map_err(|_| KaiError::not_found("この返事の対象の版が、この作品にありません"))?;
        if review::fingerprint(&store.load_model(&rev)?) != reply.fingerprint {
            return Err(KaiError::conflict("返事の対象の形が、この版の形と一致しません"));
        }
        store.add_review(reply, self.origin)
    }

    /// 1 つのリビジョンのまわりの気流を解く。作品とリビジョンは変えない。
    pub fn analyze_aero(&self, store: &Store, p: AeroParams, opt: JobOptions) -> Result<Job> {
        let params = serde_json::to_value(&p).expect("json");
        if let Some(job) = store.replay_job("kai", "aero", &params, opt.request_id.as_deref())? {
            return Ok(job);
        }
        if self.flow.is_none() {
            return Err(KaiError::new("unsupported", "この起動方法では気流を計算できません"));
        }
        // 格子に写せない依頼は、順番を待つ前に返す
        kai_geom::flow::domain(&*self.model(store, &store.revision(&p.revision_id)?)?, p.front, p.ground, p.cells, &p.wheels)?;
        self.start_job(store, "kai", "aero", params, None, opt)
    }

    fn run_aero(&self, store: &Store, owner: &mut Owner, job: &Job, dir: &Path) -> Result<Value> {
        let p: AeroParams = from_params(&job.params)?;
        let solver = self.flow.clone().ok_or_else(|| KaiError::new("unsupported", "この起動方法では気流を計算できません"))?;
        owner.progress(Some(0.01), "形を格子に写しています");
        let model = self.model(store, &store.revision(&p.revision_id)?)?;
        let domain = kai_geom::flow::domain(&model, p.front, p.ground, p.cells, &p.wheels)?;
        let (cancel, stop) = (dir.join("cancel"), self.stopping.clone());
        let mut shown = 0.0;
        let run = aero::run(
            solver.as_ref(),
            &domain,
            &mut |x| {
                // 記録はファイルに書くので、1% 進むごとにとどめる
                if x - shown >= 0.01 {
                    shown = x;
                    owner.progress(Some(0.02 + x * 0.96), "気流を計算しています");
                }
            },
            &|| cancel.exists() || stop.load(Ordering::Relaxed),
        )?;
        let (mut out, warnings) = aero::report(&domain, &run);
        owner.job.warnings = warnings;
        out["revision_id"] = json!(p.revision_id);
        out["path"] = json!(self.write_new(store, "derived", &format!("aero-{}.png", &job.id[4..]), &run.png)?);
        out["picture"] = json!("空気の速さの断面。前が右。紺は止まった空気、赤は 1.5 倍の速さ。上が中央、車輪があれば下が車輪の断面");
        Ok(out)
    }

    pub(crate) fn start_job(
        &self,
        store: &Store,
        engine: &str,
        kind: &str,
        params: Value,
        asset: Option<String>,
        opt: JobOptions,
    ) -> Result<Job> {
        let base_revision = asset.map(|id| Ok::<_, KaiError>(find_asset(&store.load()?.state, &id)?.current.clone())).transpose()?;
        // 記録を作る前に、エンジンが無いことをはっきり返す。界の作品には何も起きない (INV-007)
        let install = match engine {
            "solidcraft" => self.solidcraft()?,
            "kai" => Install { exe: PathBuf::new(), version: env!("CARGO_PKG_VERSION").into() },
            _ => self.blender()?,
        };
        let (job, owner) = store.create_job(Job {
            id: String::new(),
            kind: kind.into(),
            engine: engine.into(),
            engine_version: Some(install.version.clone()),
            origin: self.origin.into(),
            status: JobStatus::Queued,
            progress: None,
            message: "順番を待っています".into(),
            params,
            payload_sha256: String::new(),
            request_id: opt.request_id,
            retry_of: opt.retry_of,
            base_revision,
            created_at: time::now(),
            started_at: None,
            finished_at: None,
            elapsed_ms: None,
            error: None,
            result: None,
            warnings: vec![],
        })?;
        if let Some(mut owner) = owner {
            if engine == "kai" && kind == "review" {
                // 外部プロセスを使わないので、順番を待たずにその場で終える
                owner.set(JobStatus::Running)?;
                let done = from_params::<ReviewParams>(&owner.job.params)
                    .and_then(|p| self.write_review(store, &p, vec![vec![]; p.revision_ids.len()]));
                owner.finish(done);
                drop(owner);
                return store.job(&job.id);
            }
            let (kai, store) = (self.clone(), store.clone());
            let t = std::thread::spawn(move || {
                let r = kai.run_job(&store, &install, &mut owner);
                owner.finish(r);
            });
            let mut ts = self.threads.lock().unwrap();
            ts.retain(|t| !t.is_finished());
            ts.push(t);
        }
        Ok(job)
    }

    fn run_job(&self, store: &Store, install: &Install, owner: &mut Owner) -> Result<Value> {
        let stop = self.stopping.clone();
        let _slot = loop {
            if owner.cancelled() || stop.load(Ordering::Relaxed) {
                return Err(KaiError::new("cancelled", "開始前に中止しました"));
            }
            if let Some(l) = lock_file(&self.heavy_lock, Duration::from_millis(200))? {
                break l;
            }
        };
        owner.set(JobStatus::Running)?;
        let dir = owner.dir()?;
        let job = owner.job.clone();
        if job.engine == "solidcraft" {
            return self.run_solidcraft(store, install, owner, &job, &dir);
        }
        if job.kind == "aero" {
            return self.run_aero(store, owner, &job, &dir);
        }
        if job.kind == "movie" {
            return self.run_movie(store, owner, &job, &dir);
        }
        if job.kind == crate::asks::KIND {
            return self.run_still(store, owner, &job);
        }
        owner.progress(Some(0.02), "Blender を起動しています");
        if job.kind == "world_render" {
            return self.run_world_render(store, install, owner, &job, &dir);
        }
        if job.kind == "review" {
            return self.run_review(store, install, owner, &job, &dir);
        }
        let (request, timeout) = match job.kind.as_str() {
            "generate" => {
                let p: GenerateParams = from_params(&job.params)?;
                let base = match (&job.base_revision, p.edits.is_empty()) {
                    (Some(id), false) => {
                        // 原本ではなく複製を開く (INV-001)
                        std::fs::copy(store.revision_file(&store.revision(id)?, FileRole::Source)?, dir.join("base.blend"))?;
                        Some("base.blend")
                    }
                    _ => None,
                };
                (
                    json!({"mode": "generate", "base": base, "parts": blender::worker_parts(&p.parts)?, "edits": p.edits, "save_source": true}),
                    GENERATE_TIMEOUT,
                )
            }
            "import" => {
                let p: ImportParams = from_params(&job.params)?;
                std::fs::copy(store.path(&p.path)?, dir.join("source.blend"))?;
                (json!({"mode": "convert", "base": "source.blend", "save_source": false}), GENERATE_TIMEOUT)
            }
            "render" => {
                let p: RenderParams = from_params(&job.params)?;
                let m = store.load_model(&store.revision(&p.revision_id)?)?;
                std::fs::write(
                    dir.join("base.glb"),
                    glb::write(&[ExportNode { name: "model".into(), parent: None, transform: Transform::default(), model: Some(&m) }])?,
                )?;
                let mut r = job.params.clone();
                r["mode"] = json!("render");
                r["base"] = json!("base.glb");
                (r, RENDER_TIMEOUT)
            }
            k => return Err(KaiError::new("unsupported", format!("未対応の処理です: {k}"))),
        };
        let cancel = dir.join("cancel");
        let report = blender::run_worker(
            install,
            &dir,
            &request,
            timeout,
            |p, m| owner.progress(p, m),
            || cancel.exists() || stop.load(Ordering::Relaxed),
        )?;
        owner.job.warnings = report.warnings.clone();
        owner.progress(Some(0.95), "検証して登録しています");
        if job.kind == "render" {
            let bytes =
                std::fs::read(dir.join("render.png")).map_err(|_| KaiError::new("engine_failed", "レンダリング画像がありません"))?;
            let path = self.write_new(store, "derived", &format!("render-{}.png", &job.id[4..]), &bytes)?;
            let _ = std::fs::remove_file(dir.join("render.png"));
            return Ok(json!({"path": path, "device": report.device}));
        }
        let made = self.register_blender(store, &job, &dir, install, report)?;
        for f in ["base.blend", "source.blend", "display.glb"] {
            let _ = std::fs::remove_file(dir.join(f));
        }
        Self::job_result(store, owner, made)
    }

    fn job_result(store: &Store, owner: &mut Owner, made: Created) -> Result<Value> {
        owner.job.warnings = store.revision(&made.revision_id)?.warnings;
        let rev = store.revision(&made.revision_id)?;
        Ok(
            json!({"asset_id": made.asset_id, "revision_id": made.revision_id, "node_id": made.node_id, "node_ids": made.node_ids, "generation": made.generation,
            "activated": made.activated, "measurement": rev.measurement, "solid": rev.solid, "checks": rev.checks, "verification": rev.status,
            "files": rev.files.iter().map(|f| json!({"role": f.role, "path": format!("revisions/{}/{}", rev.id, f.name), "bytes": f.bytes, "sha256": f.sha256})).collect::<Vec<_>>()}),
        )
    }

    /// 界の部品の指定を SolidCraft で作り、原本・STEP・GLB をまとめて登録する。
    fn run_solidcraft(&self, store: &Store, install: &Install, owner: &mut Owner, job: &Job, dir: &Path) -> Result<Value> {
        let p: GenerateParams = from_params(&job.params)?;
        let plan = solidcraft::plan(&p.parts)?;
        owner.progress(Some(0.1), "SolidCraft でソリッドを作っています");
        let (cancel, stop) = (dir.join("cancel"), self.stopping.clone());
        let results = solidcraft::run(install, dir, &plan, GENERATE_TIMEOUT, || cancel.exists() || stop.load(Ordering::Relaxed))?;
        owner.progress(Some(0.9), "検証して登録しています");
        let model =
            glb::read(&std::fs::read(dir.join("display.glb")).map_err(|_| KaiError::new("engine_failed", "表示用の GLB がありません"))?)?;
        let (solid, checks) = solidcraft::verify(&plan, &p.parts, &results, &model);
        let files = [(FileRole::Source, "source.sc"), (FileRole::Solid, "solid.step"), (FileRole::Display, "display.glb")];
        let made = self.register(
            store,
            &Edit {
                origin: job.origin.clone(),
                label: format!("SolidCraft: {}", p.name.as_deref().unwrap_or("修正版")),
                ..Default::default()
            },
            Incoming {
                asset_id: p.asset_id,
                base_revision: job.base_revision.clone(),
                name: p.name.unwrap_or_else(|| "モデル".into()),
                note: p.note.unwrap_or_else(|| "SolidCraft で生成".into()),
                provenance: Provenance {
                    engine: "solidcraft".into(),
                    engine_version: install.version.clone(),
                    prompt: p.prompt,
                    params: job.params.clone(),
                    job_id: Some(job.id.clone()),
                    original_name: None,
                },
                recipe: None,
                files: files.iter().map(|(r, f)| (*r, f.to_string(), dir.join(f))).collect(),
                model,
                solid,
                checks,
                warnings: solidcraft::losses(&p.parts, &install.version),
                transform: Transform::default(),
            },
        )?;
        for (_, f) in files {
            let _ = std::fs::remove_file(dir.join(f));
        }
        Self::job_result(store, owner, made)
    }

    fn register_blender(&self, store: &Store, job: &Job, dir: &Path, install: &Install, report: Report) -> Result<Created> {
        let display = dir.join("display.glb");
        let bytes = std::fs::read(&display).map_err(|_| KaiError::new("engine_failed", "表示用の GLB がありません"))?;
        let model = glb::read(&bytes)?;
        let m = measure(&model);
        let mut checks = Vec::new();
        match &report.measured {
            Some(b) => {
                checks.push(Check::size("blender.size", "Blender の計測と界の計測の寸法が一致", b.size, m.size));
                checks.push(Check::new(
                    "blender.triangles",
                    "三角形の数が一致",
                    b.triangles == m.triangles,
                    format!("Blender {} / 界 {}", b.triangles, m.triangles),
                ));
                let diff = (b.area - m.area).abs() / b.area.max(1e-12);
                checks.push(Check::new(
                    "blender.area",
                    "表面積が一致",
                    diff <= 1.0e-3,
                    format!("Blender {:.6} m² / 界 {:.6} m² / 許容 0.1%", b.area, m.area),
                ));
            }
            None => checks.push(Check::unverified("blender.size", "Blender の計測との一致", "Blender から計測結果が届いていません")),
        }
        let (asset_id, name, note, prompt, original) = if job.kind == "generate" {
            let p: GenerateParams = from_params(&job.params)?;
            for part in &p.parts {
                let title = format!("「{}」の寸法・位置・向きが依頼どおり", part.name);
                let id = "request.part";
                let Some(r) = report.parts.iter().find(|r| r.requested == part.name) else {
                    checks.push(Check::unverified(id, &title, "Blender から部品の計測が届いていません"));
                    continue;
                };
                let size = part.nominal_size()?;
                let tol = size.iter().fold(1.0e-5f32, |a, b| a.max(b * 1.0e-4));
                let moved = (0..3).map(|i| (part.location[i] - r.location[i]).abs()).fold(0.0, f32::max);
                let place = moved <= tol.max(part.location.iter().fold(0.0f32, |a, b| a.max(b.abs())) * 1.0e-5);
                // 丸めやくり抜きで外形が小さくなるのは正しい (円錐の縁など)。依頼の寸法は加工前の形で確かめ、加工後は大きくならないことを見る
                let fits = (0..3).all(|i| (r.size[i] - size[i]).abs() <= tol && r.outer[i] <= size[i] + tol);
                let mut want = Transform { translation: part.location, ..Default::default() };
                want.set_euler_deg(part.rotation_deg);
                let Some(back) = kai_geom::measure::size_before_placing(&model, &r.object, want.matrix()) else {
                    checks.push(Check::unverified(id, &title, "表示用の形に、この部品が見つかりません"));
                    continue;
                };
                // 頼んだ向きで置かれていなければ、元に戻した寸法が合わない
                let turned = (0..3).map(|i| (back[i] - r.outer[i]).abs()).fold(0.0, f32::max);
                let slack = tol.max(part.location.iter().fold(0.0f32, |a, b| a.max(b.abs())) * 1.0e-5);
                checks.push(Check::new(
                    id,
                    &title,
                    place && fits && turned <= slack,
                    format!(
                        "依頼 {size:?} m / 加工前 {:?} m / 加工後の外形 {:?} m / 位置の差 {moved:.6} m / 向きを戻した寸法の差 {turned:.6} m",
                        r.size, r.outer
                    ),
                ));
                if part.uses_loft() {
                    let own = model.parts.iter().filter(|p| p.object_name() == r.object).cloned().collect();
                    let open = measure(&Model { parts: own, warnings: vec![] }).open_edges;
                    checks.push(Check::new(
                        "loft.closed",
                        &format!("「{}」がくり抜いた後も閉じている", part.name),
                        open == 0,
                        format!("開いた縁 {open}"),
                    ));
                }
            }
            if !p.edits.is_empty() {
                checks.push(Check::unverified("request.edits", "部品への修正が依頼どおり", "修正した部品ごとの照合はまだ実装していません"));
            }
            (p.asset_id, p.name, p.note, p.prompt, None)
        } else {
            let p: ImportParams = from_params(&job.params)?;
            let file = p.path.rsplit('/').next().unwrap_or("model").to_string();
            (
                p.asset_id,
                p.name.or_else(|| Some(file.trim_end_matches(".blend").chars().take(80).collect())),
                p.note.or(Some(".blend を取り込み".into())),
                p.prompt,
                Some(file),
            )
        };
        self.register(
            store,
            &Edit {
                origin: job.origin.clone(), label: format!("Blender: {}", name.as_deref().unwrap_or("修正版")), ..Default::default()
            },
            Incoming {
                asset_id,
                base_revision: job.base_revision.clone(),
                name: name.unwrap_or_else(|| "モデル".into()),
                note: note.unwrap_or_else(|| "Blender で生成".into()),
                provenance: Provenance {
                    engine: "blender".into(),
                    engine_version: install.version.clone(),
                    prompt,
                    params: job.params.clone(),
                    job_id: Some(job.id.clone()),
                    original_name: original,
                },
                recipe: None,
                files: vec![
                    (FileRole::Source, "source.blend".into(), dir.join("source.blend")),
                    (FileRole::Display, "display.glb".into(), display),
                ],
                model,
                solid: None,
                checks,
                warnings: report.warnings,
                transform: Transform::default(),
            },
        )
    }

    pub fn wait_job(&self, store: &Store, id: &str, wait: Duration) -> Result<Job> {
        let until = std::time::Instant::now() + wait;
        loop {
            let j = store.job(id)?;
            if j.status.is_done() || std::time::Instant::now() >= until {
                return Ok(j);
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    /// この界が始めて、まだ終わっていない処理があるか。どの作品のものでも、閉じると止まる。
    pub fn working(&self) -> bool {
        self.threads.lock().unwrap().iter().any(|t| !t.is_finished())
    }

    /// 終了時に、自分が始めたジョブだけを止めて片付ける。
    pub fn shutdown(&self) {
        self.stopping.store(true, Ordering::Relaxed);
        for t in std::mem::take(&mut *self.threads.lock().unwrap()) {
            let _ = t.join();
        }
    }

    /// 原本の複製を作って Blender の画面で開く。戻すときは取り込みで新しい版にする。
    pub fn open_in_blender(&self, store: &Store, id: &str) -> Result<Value> {
        let rev = store.revision(id)?;
        let src = store.revision_file(&rev, FileRole::Source)?;
        if src.extension().is_none_or(|e| e != "blend") {
            return Err(KaiError::new("unsupported", "Blender で開ける原本がありません"));
        }
        let install = self.blender()?;
        let rel = format!("work/{}-{}.blend", rev.id, time::now_ms());
        let copy = store.path(&rel)?;
        std::fs::copy(src, &copy)?;
        process::open_gui(&install.exe, &["--disable-autoexec".into(), copy.to_string_lossy().into_owned()], store.root())?;
        Ok(json!({"work_copy": rel, "note": "保存したら asset_import でこのファイルを取り込むと、新しい版になります"}))
    }

    pub fn engines(&self) -> Value {
        let cad = match self.solidcraft() {
            Ok(i) => {
                json!({"id": "solidcraft", "name": "SolidCraft", "status": "available", "version": i.version, "capabilities": solidcraft::capabilities()})
            }
            Err(e) => {
                json!({"id": "solidcraft", "name": "SolidCraft", "status": "unavailable", "reason": e.message, "capabilities": solidcraft::capabilities()})
            }
        };
        let blender = match self.blender() {
            Ok(i) => {
                json!({"id": "blender", "name": "Blender", "status": "available", "version": i.version, "capabilities": blender::capabilities()})
            }
            Err(e) => {
                json!({"id": "blender", "name": "Blender", "status": "unavailable", "reason": e.message, "capabilities": blender::capabilities()})
            }
        };
        json!([
            {"id": "kai", "name": "界", "status": "available", "version": env!("CARGO_PKG_VERSION"),
             "capabilities": {"primitives": ["box", "sphere", "cylinder", "plane", "conifer", "rock"], "measure": true, "validate": true, "import": ["glb"], "export": ["glb"], "preview": self.renderer.is_some(), "keyframes": true, "world": crate::world::capabilities(), "aero_comparison": self.flow.is_some()}},
            blender,
            cad,
            {"id": "unreal", "name": "Unreal Engine", "status": "not_implemented",
             "reason": "GLB と台帳の受け渡しと検査に対応。Editor の自動起動・撮影は未実装。導入状態は検出しません",
             "capabilities": {"exchange": ["world_unreal_export", "world_unreal_inspect"], "launch": false, "render": false}},
        ])
    }
}

/// GLB に添えるファイル。プロジェクトの中にあり、役割に合う種類のものだけを受け付ける。
fn companion(store: &Store, rel: &str, role: FileRole) -> Result<(PathBuf, String)> {
    let path = store.path(rel)?;
    let meta = std::fs::metadata(&path).map_err(|_| KaiError::not_found(format!("{rel} がありません")))?;
    if !meta.is_file() || meta.len() > glb::MAX_BYTES as u64 {
        return Err(KaiError::new("limit_exceeded", "ファイルではないか、大きすぎます (上限 512 MiB)"));
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let ok: &[&str] = if role == FileRole::Solid { &["step", "stp"] } else { &["sc", "solidcraft", "blend", "fcstd", "step", "stp"] };
    if !ok.contains(&ext.as_str()) {
        return Err(KaiError::new("unsupported", format!("この役割で添えられるのは {} です", ok.join(" / "))));
    }
    Ok((path, ext))
}

pub(crate) fn from_params<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|e| KaiError::corrupt(format!("処理の内容を読めません: {e}")))
}

fn recipe_incoming(
    asset_id: Option<String>,
    base: Option<String>,
    name: &str,
    recipe: Recipe,
    about: About,
    transform: Transform,
) -> Result<Incoming> {
    let model = build_recipe(&recipe)?;
    let size = measure(&model).size;
    Ok(Incoming {
        asset_id,
        base_revision: base,
        name: name.into(),
        note: about.note,
        provenance: Provenance {
            engine: "kai".into(),
            engine_version: env!("CARGO_PKG_VERSION").into(),
            prompt: about.prompt,
            params: json!(recipe),
            job_id: None,
            original_name: None,
        },
        checks: vec![if recipe.primitive.is_natural() {
            // 枝や割れ方は seed で変わる。頼んだ大きさから大きく外れていないことだけを見る
            let want = recipe.primitive.nominal_size();
            let ok = (0..3).all(|i| (0.6..=1.4).contains(&(size[i] / want[i])));
            Check::new("request.size", "大きさが依頼のおよそ ±40% 以内", ok, format!("依頼 {want:?} m / 実測 {size:?} m"))
        } else {
            Check::size("request.size", "寸法が依頼どおり", recipe.primitive.nominal_size(), size)
        }],
        recipe: Some(recipe),
        files: vec![],
        model,
        solid: None,
        warnings: vec![],
        transform,
    })
}

fn same_measurement(a: &Measurement, b: &Measurement) -> bool {
    a.vertices == b.vertices && a.triangles == b.triangles && a.size == b.size && (a.area - b.area).abs() <= 1e-9 * b.area.abs().max(1.0)
}

pub fn rev_summary(r: &Revision) -> Value {
    json!({"revision_id": r.id, "asset_id": r.asset_id, "number": r.number, "parent": r.parent, "created_at": r.created_at, "note": r.note,
        "engine": r.provenance.engine, "engine_version": r.provenance.engine_version, "prompt": r.provenance.prompt, "job_id": r.provenance.job_id,
        "size_m": r.measurement.size, "triangles": r.measurement.triangles, "vertices": r.measurement.vertices, "area_m2": r.measurement.area,
        "volume_m3": r.measurement.volume, "solid": r.solid, "materials": r.measurement.materials, "verification": r.status, "warnings": r.warnings,
        "files": r.files.iter().map(|f| json!({"role": f.role, "name": f.name})).collect::<Vec<_>>()})
}

pub fn find_asset<'a>(s: &'a SceneState, id: &str) -> Result<&'a Asset> {
    s.assets.iter().find(|a| a.id == id).ok_or_else(|| KaiError::not_found(format!("モデル {id} がありません")))
}

pub(crate) fn find_node<'a>(nodes: &'a [Node], id: &str) -> Result<&'a Node> {
    nodes.iter().find(|n| n.id == id).ok_or_else(|| KaiError::not_found(format!("配置 {id} がありません")))
}

/// 親をたどったワールド変換。`time` があればキーフレームで動かす。
pub fn world_matrix(nodes: &[Node], id: &str, time: Option<f32>) -> Mat4 {
    let index: HashMap<&str, &Node> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut m = Mat4::IDENTITY;
    let mut cur = index.get(id);
    let mut left = nodes.len();
    while let Some(n) = cur {
        let t = time.and_then(|t| kai_geom::sample(&n.keyframes, t)).unwrap_or(n.transform);
        m = t.matrix() * m;
        left = left.saturating_sub(1);
        cur = if left == 0 { None } else { n.parent.as_deref().and_then(|p| index.get(p)) };
    }
    m
}

/// 親から子へ値を伝える。どのノードも 1 度だけ計算するので、数に比例した時間で終わる。
/// 親が見つからなければ `root` から始め、循環していれば `cycle` を使う。
fn inherit<T: Copy>(nodes: &[Node], root: T, cycle: T, f: impl Fn(T, &Node) -> T) -> HashMap<&str, T> {
    let index: HashMap<&str, usize> = nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let mut done: Vec<Option<T>> = vec![None; nodes.len()];
    let mut waiting = vec![false; nodes.len()];
    for start in 0..nodes.len() {
        let (mut stack, mut cur, mut value) = (Vec::new(), Some(start), root);
        while let Some(i) = cur {
            if let Some(v) = done[i] {
                value = v;
                break;
            }
            if waiting[i] {
                value = cycle;
                break;
            }
            waiting[i] = true;
            stack.push(i);
            cur = nodes[i].parent.as_deref().and_then(|p| index.get(p).copied());
        }
        for i in stack.into_iter().rev() {
            value = f(value, &nodes[i]);
            done[i] = Some(value);
        }
    }
    nodes.iter().zip(done).map(|(n, v)| (n.id.as_str(), v.unwrap_or(cycle))).collect()
}

/// 全部のノードのワールド変換。
pub fn world_matrices(nodes: &[Node], time: Option<f32>) -> HashMap<&str, Mat4> {
    inherit(nodes, Mat4::IDENTITY, Mat4::IDENTITY, |parent, n| {
        parent * time.and_then(|t| kai_geom::sample(&n.keyframes, t)).unwrap_or(n.transform).matrix()
    })
}

/// 自分も親も表示になっているノード。
pub fn visible_nodes(nodes: &[Node]) -> std::collections::HashSet<&str> {
    inherit(nodes, true, false, |parent, n| parent && n.visible).into_iter().filter(|(_, v)| *v).map(|(id, _)| id).collect()
}

pub fn visible(nodes: &[Node], n: &Node) -> bool {
    let mut cur = Some(n);
    let mut left = nodes.len() + 1;
    while let Some(c) = cur {
        left -= 1;
        if !c.visible || left == 0 {
            return false;
        }
        cur = c.parent.as_ref().and_then(|p| nodes.iter().find(|x| x.id == *p));
    }
    true
}
