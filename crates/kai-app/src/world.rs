//! 「世界」と「撮影」の画面。編集はすべて `Kai::edit_world` に渡し、重い計算は裏で行う。

use crate::app::{ACCENT, App, BAD, GOOD, MUTED, Msg, WARN};
use crate::panels::{engine_name, material_ui, section, xyz};
use crate::viewport::Mode;
use eframe::egui::{self, Color32, DragValue, PointerButton, RichText};
use glam::{Mat4, Vec3};
use kai_core::geom::terrain::{Relief, Road, Surface, Terrain};
use kai_core::geom::{Bounds, Ease, Keyframe, Primitive, Transform, pick, scatter::Rules};
use kai_core::model::{Node, Recipe, Revision, WorldRef};
use kai_core::service::{About, world_matrices};
use kai_core::world::*;
use kai_core::{Edit, Kai, KaiError, Result, Store};
use kai_render::{Camera, WorldScene};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Modeling,
    World,
    Cinema,
}

#[derive(Clone, PartialEq, Eq, Default)]
pub enum Pick {
    #[default]
    Sky,
    Terrain,
    Node(String),
    Road(String),
    Scatter(String),
    Light(String),
    Camera(String),
}

pub struct Loaded {
    pub at: WorldRef,
    /// 造形で作成前まで戻しても、世界が参照している版は残る。
    pub pinned: HashMap<String, Revision>,
    pub state: WorldState,
    pub land: Arc<Land>,
    pub frame: Frame,
}

pub enum News {
    Loaded(Box<Loaded>, Vec<Option<String>>),
    /// 保存していない値で作った見え方
    Preview(Box<Frame>),
    Made(String),
    Failed(KaiError),
}

#[derive(Default)]
pub struct Studio {
    pub id: Option<String>,
    pub loaded: Option<Loaded>,
    /// 触っている途中の値。確定するまで保存しない
    pub draft: Option<WorldState>,
    /// 途中の値の見え方を作り直す必要がある
    stale: bool,
    /// すでに保存を頼んだ値。同じ値を 2 度は頼まない
    sent: Option<WorldState>,
    preview: Option<Frame>,
    queue: Vec<(String, Vec<WorldOp>)>,
    pub busy: bool,
    pub pick: Pick,
    /// 撮影用カメラから見ている
    pub through: Option<String>,
    pub quality: Quality,
    pub time: f32,
    pub inspect_first_frame: bool,
    pub playing: bool,
    /// 再生する範囲と、動画にする範囲 (秒)。None なら動きの全部
    pub range: Option<[f32; 2]>,
    pub moving: crate::movie::MoveForm,
    pub movie: crate::movie::MovieForm,
    pub print: crate::production::Print,
    pub grab: Option<(String, Vec3, Transform)>,
    moved: Option<(String, Transform)>,
    pub new_name: Option<String>,
    pub effects: Option<crate::motion::EffectsTab>,
    failed: Option<WorldRef>,
    fit: bool,
    pub problems: Vec<String>,
}

impl Studio {
    pub fn new(quality: Quality) -> Self {
        Self { quality, ..Default::default() }
    }

    /// 検査から先頭コマを選んだ場合だけ、停止中の 0 秒も原形と区別する。
    pub fn sample_time(&self) -> Option<f32> {
        (self.playing || self.time > 0. || self.inspect_first_frame).then_some(self.time)
    }

    /// いま画面に見せているもの。途中の値・再生時刻・掴んで動かしている分を含む。描く・選ぶ・枠を出す所のすべてで使う。
    fn shown(&self) -> Option<Frame> {
        let (l, s) = (self.loaded.as_ref()?, self.state()?);
        let mut f = self.preview.as_ref().unwrap_or(&l.frame).clone();
        let time = self.sample_time();
        if self.moved.is_some() || (time.is_some() && s.nodes.iter().any(|n| !n.keyframes.is_empty())) {
            let mut nodes = s.nodes.clone();
            if let Some((id, t)) = &self.moved
                && let Some(n) = nodes.iter_mut().find(|n| n.id == *id)
            {
                // 触っている間は、動きではなく手元の値を見せる
                n.transform = *t;
                n.keyframes.clear();
            }
            let at: HashMap<String, Mat4> = world_matrices(&nodes, time).into_iter().map(|(id, m)| (id.to_string(), m)).collect();
            f.preview_move(&at);
        }
        if let Some(t) = time {
            f.apply_conditions(s, t);
        }
        Some(f)
    }

    /// 画面に出ている物の中心。
    pub fn center_of(&self, node: &str) -> Option<[f32; 3]> {
        let f = self.shown()?;
        let found = f.batches.iter().find_map(|b| Some((b, b.owners.iter().position(|o| o == node)?)));
        let (b, i) = found?;
        Some(kai_core::geom::measure::model_bounds(&b.model, b.worlds[i])?.center().to_array())
    }

    pub fn can_print(&self) -> bool {
        self.loaded.as_ref().is_some_and(|l| self.id.as_deref() == Some(&l.at.id))
            && !self.busy
            && self.draft.is_none()
            && self.sent.is_none()
            && self.queue.is_empty()
            && self.moved.is_none()
            && self.grab.is_none()
            && !self.playing
    }

    /// 「静止画を撮る」の依頼。
    fn still(&self, world_id: &str, camera: &str) -> CaptureParams {
        let draft = self.print.finish == crate::production::Finish::Draft;
        CaptureParams {
            base_generation: self.loaded.as_ref().map(|l| l.at.generation),
            world_id: world_id.into(),
            camera_id: Some(camera.into()),
            eye: None,
            look_at: None,
            width: if draft { 640 } else { 1920 },
            height: if draft { 360 } else { 1080 },
            quality: if draft { Quality::Draft } else { Quality::High },
            time: self.sample_time(),
        }
    }

    /// 「Cycles で描いて比べる」の依頼。
    pub(crate) fn compared(&self, world_id: &str, camera: &str) -> WorldRenderParams {
        WorldRenderParams {
            world_id: world_id.into(),
            camera_id: Some(camera.into()),
            width: 1280,
            height: 720,
            samples: 128,
            lens: None,
            cpu: false,
            base_generation: self.loaded.as_ref().map(|l| l.at.generation),
            time: self.sample_time(),
            head: None,
        }
    }

    pub fn state(&self) -> Option<&WorldState> {
        self.draft.as_ref().or(self.loaded.as_ref().map(|l| &l.state))
    }
}

/// 世界の全体を読み、描けるところまで用意する。
fn load(kai: &Kai, store: &Store, id: &str) -> Result<Loaded> {
    let (at, state, warnings) = kai.world(store, id)?;
    let land = kai.land(store, &state)?;
    let mut frame = kai.frame(store, &state, None)?;
    frame.warnings.extend(warnings);
    let mut pinned = HashMap::new();
    for n in &state.nodes {
        if let Some(id) = &n.revision
            && !pinned.contains_key(id)
            && let Ok(r) = store.revision(id)
            && r.id == *id
            && n.asset.as_ref() == Some(&r.asset_id)
        {
            pinned.insert(id.clone(), r);
        }
    }
    Ok(Loaded { at, state, land, frame, pinned })
}

impl App {
    /// 裏の仕事は 1 つずつ。編集 → 読み直し → 途中の値の見え方、の順に優先する。
    pub fn studio_step(&mut self, ctx: &egui::Context) {
        let Some(o) = &self.open else { return };
        if self.stage == Stage::Modeling || self.studio.busy {
            return;
        }
        let store = o.store.clone();
        let list = &o.snap.project.worlds;
        if self.studio.id.as_ref().is_none_or(|id| !list.iter().any(|w| w.id == *id)) {
            self.studio.id = list.first().map(|w| w.id.clone());
            self.studio.loaded = None;
            self.studio.draft = None;
        }
        let Some(id) = self.studio.id.clone() else { return };
        let now = list.iter().find(|w| w.id == id).cloned();
        let seen = self.studio.loaded.as_ref().filter(|l| l.at.id == id).map(|l| l.at.generation);
        if let (Some(base), false) = (seen, self.studio.queue.is_empty()) {
            let (label, ops) = self.studio.queue.remove(0);
            self.studio.busy = true;
            self.background(ctx, move |kai| {
                let edit = Edit { label, origin: "ui".into(), base_generation: Some(base), ..Default::default() };
                let done = kai.edit_world(&store, &edit, &id, &ops).and_then(|e| Ok((load(kai, &store, &id)?, e.ids)));
                Msg::World(done.map_or_else(News::Failed, |(l, ids)| News::Loaded(Box::new(l), ids)))
            });
        } else if now.as_ref().map(|w| w.generation) > seen && now != self.studio.failed {
            self.studio.busy = true;
            self.background(ctx, move |kai| {
                Msg::World(load(kai, &store, &id).map_or_else(News::Failed, |l| News::Loaded(Box::new(l), vec![])))
            });
        } else if self.studio.stale
            && let Some(d) = self.studio.draft.clone()
        {
            self.studio.busy = true;
            self.studio.stale = false;
            self.background(ctx, move |kai| {
                Msg::World(kai.frame(&store, &d, None).map_or_else(News::Failed, |f| News::Preview(Box::new(f))))
            });
        }
    }

    pub fn studio_news(&mut self, n: News) {
        self.studio.busy = false;
        match n {
            // 読んでいる間に、別の世界か作品へ移っていた
            News::Loaded(l, _) if self.studio.id.as_ref() != Some(&l.at.id) => {}
            News::Loaded(l, ids) => {
                self.studio.fit |= self.studio.loaded.as_ref().is_none_or(|o| o.at.id != l.at.id);
                if let Some(id) = ids.into_iter().flatten().next_back() {
                    let s = &l.state;
                    self.studio.pick = if s.nodes.iter().any(|x| x.id == id) {
                        Pick::Node(id)
                    } else if s.roads.iter().any(|x| x.id == id) {
                        Pick::Road(id)
                    } else if s.scatters.iter().any(|x| x.id == id) {
                        Pick::Scatter(id)
                    } else if s.lights.iter().any(|x| x.id == id) {
                        Pick::Light(id)
                    } else if s.cameras.iter().any(|x| x.id == id) {
                        Pick::Camera(id)
                    } else {
                        self.studio.pick.clone()
                    };
                }
                for w in &l.frame.warnings {
                    self.say(w.clone(), WARN);
                }
                self.studio.loaded = Some(*l);
                self.studio.failed = None;
                if self.studio.queue.is_empty() {
                    self.studio.sent = None;
                }
                // 確定を待つ編集がまだあれば、途中の値を見せ続ける
                if self.studio.queue.is_empty() && !self.studio.stale {
                    self.studio.draft = None;
                    self.studio.preview = None;
                    self.studio.moved = None;
                }
            }
            News::Preview(f) => self.studio.preview = self.studio.draft.is_some().then_some(*f),
            News::Made(text) => self.say(text, GOOD),
            News::Failed(e) => {
                let text = if e.code == "conflict" {
                    "ほかの編集が先に入ったため、最新の世界を読み直しました。もう一度操作してください".into()
                } else {
                    e.message
                };
                self.say(text, BAD);
                self.studio.queue.clear();
                self.studio.sent = None;
                self.studio.draft = None;
                self.studio.preview = None;
                self.studio.moved = None;
                // 同じ失敗を繰り返し読みに行かない
                let id = self.studio.id.clone();
                self.studio.failed =
                    self.open.as_ref().and_then(|o| o.snap.project.worlds.iter().find(|w| Some(&w.id) == id.as_ref()).cloned());
                if self.studio.loaded.is_some() && e.code == "conflict" {
                    self.studio.failed = None;
                }
            }
        }
    }

    pub fn world_ops(&mut self, label: &str, ops: Vec<WorldOp>) {
        self.studio.queue.push((label.into(), ops));
    }

    fn world_step(&mut self, forward: bool) {
        let Some(l) = &self.studio.loaded else { return };
        let (id, base) = (l.at.id.clone(), l.at.generation);
        self.act(if forward { "やり直す" } else { "元に戻す" }, |k, s, _| k.step_world(s, &id, Some(base), forward));
        self.studio.draft = None;
        self.studio.preview = None;
    }

    pub fn world_can_step(&self) -> (bool, bool) {
        self.studio
            .loaded
            .as_ref()
            .map_or((false, false), |l| (l.state.parent.is_some() && !self.studio.busy, !l.at.redo.is_empty() && !self.studio.busy))
    }
    pub fn world_undo(&mut self) {
        self.world_step(false);
    }
    pub fn world_redo(&mut self) {
        self.world_step(true);
    }

    /// 途中の値を書き換える。`done` で確定し、1 つの編集として保存する。
    fn tweak(&mut self, label: &str, changed: bool, done: bool, next: WorldState, op: impl FnOnce(&WorldState) -> WorldOp) {
        if changed {
            self.studio.draft = Some(next);
            self.studio.stale = true;
        }
        if done
            && let (Some(d), Some(l)) = (&self.studio.draft, &self.studio.loaded)
            && *d != l.state
            && self.studio.sent.as_ref() != Some(d)
        {
            let op = op(d);
            self.studio.sent = Some(d.clone());
            self.world_ops(label, vec![op]);
        }
    }

    // ---- 左 ----

    pub fn world_left(&mut self, ui: &mut egui::Ui) {
        section(ui, "世界");
        let Some(o) = &self.open else { return };
        let refs: Vec<String> = o.snap.project.worlds.iter().map(|w| w.id.clone()).collect();
        let name = self.studio.loaded.as_ref().map(|l| l.state.name.clone()).unwrap_or_else(|| "読み込み中".into());
        ui.horizontal(|ui| {
            if !refs.is_empty() {
                egui::ComboBox::from_id_salt("worlds").width(150.0).selected_text(name).show_ui(ui, |ui| {
                    for (i, id) in refs.iter().enumerate() {
                        let here = self.studio.id.as_ref() == Some(id);
                        let text = match (&self.studio.loaded, here) {
                            (Some(l), true) => l.state.name.clone(),
                            _ => format!("世界 {}", i + 1),
                        };
                        if ui.selectable_label(here, text).clicked() && !here {
                            let quality = self.studio.quality;
                            self.studio = Studio { id: Some(id.clone()), quality, busy: self.studio.busy, ..Default::default() };
                        }
                    }
                });
            }
            if ui.button("新しい世界").clicked() {
                self.studio.new_name = Some(String::new());
            }
        });
        let Some(s) = self.studio.state().cloned() else {
            if refs.is_empty() {
                ui.label(RichText::new("世界を作ると、造形で作ったモデルを地形の上に並べ、空・光・カメラを決められます。").color(MUTED));
            }
            return;
        };
        let mut go = None;
        section(ui, "環境");
        for (p, name) in [(Pick::Sky, "空と太陽"), (Pick::Terrain, "地形")] {
            if ui.selectable_label(self.studio.pick == p, name).clicked() {
                go = Some(p);
            }
        }
        for r in &s.roads {
            if ui.selectable_label(self.studio.pick == Pick::Road(r.id.clone()), format!("道路　{}", r.name)).clicked() {
                go = Some(Pick::Road(r.id.clone()));
            }
        }
        for r in &s.scatters {
            if ui.selectable_label(self.studio.pick == Pick::Scatter(r.id.clone()), format!("散布　{}", r.name)).clicked() {
                go = Some(Pick::Scatter(r.id.clone()));
            }
        }
        for l in &s.lights {
            if ui.selectable_label(self.studio.pick == Pick::Light(l.id.clone()), format!("ライト　{}", l.name)).clicked() {
                go = Some(Pick::Light(l.id.clone()));
            }
        }
        let at = self.target_on_ground();
        ui.horizontal_wrapped(|ui| {
            if s.terrain.is_none() && ui.small_button("地形を足す").clicked() {
                self.world_ops("地形を足す", vec![WorldOp::SetTerrain { terrain: valley() }]);
                go = Some(Pick::Terrain);
            }
            if ui.small_button("道路を足す").clicked() {
                let road = Road {
                    points: vec![[at.x, at.z - 60.0], [at.x + 6.0, at.z], [at.x, at.z + 60.0]],
                    width_m: 7.0,
                    shoulder_m: 12.0,
                    snow: 0.0,
                    markings: true,
                };
                self.world_ops("道路を足す", vec![WorldOp::SetRoad { id: None, name: "道路".into(), road }]);
            }
            if ui.small_button("ライトを足す").clicked() {
                let light = Light {
                    id: String::new(),
                    name: "ライト".into(),
                    kind: LightKind::Point,
                    location: (at + Vec3::Y * 3.0).to_array(),
                    direction: [0.0, -1.0, 0.0],
                    color: [1.0, 0.85, 0.65],
                    power_w: 1000.0,
                    cone_deg: 60.0,
                    visible: true,
                };
                self.world_ops("ライトを足す", vec![WorldOp::SetLight { light }]);
            }
        });

        section(ui, "置いたもの");
        if s.nodes.is_empty() {
            ui.label(RichText::new("下のモデルの棚から置けます。").color(MUTED).size(12.0));
        }
        let mut stack: Vec<(usize, usize)> =
            s.nodes.iter().enumerate().rev().filter(|(_, n)| n.parent.is_none()).map(|(i, _)| (i, 0)).collect();
        let mut show = None;
        while let Some((i, depth)) = stack.pop() {
            let n = &s.nodes[i];
            ui.horizontal(|ui| {
                ui.add_space(depth as f32 * 14.0);
                let mut v = n.visible;
                if ui.checkbox(&mut v, "").on_hover_text("表示").changed() {
                    show = Some((n.id.clone(), v));
                }
                let row = ui.selectable_label(self.studio.pick == Pick::Node(n.id.clone()), &n.name);
                if row.clicked() || row.secondary_clicked() {
                    self.studio.pick = Pick::Node(n.id.clone());
                }
                if self.studio.pick == Pick::Node(n.id.clone()) {
                    self.selection_menu(&row);
                }
                if let Some(r) = n.revision.as_ref().and_then(|r| self.studio.loaded.as_ref()?.pinned.get(r)) {
                    ui.label(RichText::new(format!("r{} 固定", r.number)).color(MUTED).size(11.5));
                }
            });
            stack.extend(s.nodes.iter().enumerate().rev().filter(|(_, c)| c.parent.as_ref() == Some(&n.id)).map(|(j, _)| (j, depth + 1)));
        }
        if let Some((id, v)) = show {
            self.world_ops(if v { "表示" } else { "非表示" }, vec![update(&id, |u| u.visible = Some(v))]);
        }

        section(ui, "モデルの棚");
        ui.label(RichText::new("置くと、いまの版が固定されます。").color(MUTED).size(11.5));
        let assets = self.open.as_ref().map(|o| o.snap.state.assets.clone()).unwrap_or_default();
        let mut ops = None;
        for a in &assets {
            ui.horizontal(|ui| {
                if ui.small_button("置く").on_hover_text("画面の中央の地面に置く").clicked() {
                    ops = Some((
                        format!("{}を置く", a.name),
                        WorldOp::Place {
                            asset_id: a.id.clone(),
                            revision_id: None,
                            name: None,
                            location: [at.x, 0.0, at.z],
                            rotation_deg: [0.0; 3],
                            scale: None,
                            snap: Some(Snap::Ground),
                            parent: None,
                        },
                    ));
                }
                if ui.small_button("散らす").on_hover_text("画面の中央の周りに、間隔を保って並べる").clicked() {
                    let size = self
                        .open
                        .as_ref()
                        .and_then(|o| o.revision(&a.current))
                        .map_or(1.0, |r| r.measurement.size[0].max(r.measurement.size[2]));
                    ops = Some((
                        format!("{}を散らす", a.name),
                        WorldOp::SetScatter {
                            id: None,
                            name: a.name.clone(),
                            asset_id: a.id.clone(),
                            revision_id: None,
                            visible: true,
                            rules: spread(at, size),
                        },
                    ));
                }
                let r = self.open.as_ref().and_then(|o| o.revision(&a.current));
                ui.label(&a.name);
                if let Some(r) = r {
                    ui.label(RichText::new(format!("{} r{}", engine_name(&r.provenance.engine), r.number)).color(MUTED).size(11.5));
                }
            });
        }
        if let Some((label, op)) = ops {
            self.world_ops(&label, vec![op]);
        }
        ui.horizontal(|ui| {
            let seed = assets.len() as u32 + 1;
            for (label, primitive) in [
                ("針葉樹を作る", Primitive::Conifer { height: 9.0, seed, snow: 0.6 }),
                ("岩を作る", Primitive::Rock { size: [1.6, 1.0, 1.3], seed, snow: 0.5 }),
            ] {
                if ui.small_button(label).on_hover_text("界の生成器で作り、モデルの棚に足す").clicked() {
                    let name = format!("{} {seed}", primitive.label());
                    self.act(&name.clone(), |k, s, e| {
                        k.create_primitive(
                            s,
                            e,
                            &name,
                            Recipe { primitive, material: Default::default() },
                            Transform::default(),
                            About::note("界の生成器で作成"),
                        )
                    });
                }
            }
        });
        if let Some(p) = go {
            self.studio.pick = p;
        }
    }

    pub fn cinema_left(&mut self, ui: &mut egui::Ui) {
        section(ui, "撮影用カメラ");
        let Some(s) = self.studio.state().cloned() else {
            ui.label(RichText::new("先に「世界」で世界を作ってください。").color(MUTED));
            return;
        };
        if s.cameras.is_empty() {
            ui.label(RichText::new("いまの視点からカメラを置けます。").color(MUTED));
        }
        for c in &s.cameras {
            ui.horizontal(|ui| {
                if ui.selectable_label(self.studio.pick == Pick::Camera(c.id.clone()), &c.name).clicked() {
                    self.studio.pick = Pick::Camera(c.id.clone());
                    if self.studio.through.is_some() {
                        self.studio.through = Some(c.id.clone());
                    }
                }
                ui.label(RichText::new(format!("{:.0} mm", c.focal_length_mm)).color(MUTED).size(11.5));
                if s.active_camera.as_ref() == Some(&c.id) {
                    ui.label(RichText::new("使用中").color(ACCENT).size(11.5));
                }
            });
        }
        if ui.button("いまの視点にカメラを置く").clicked() {
            let v = self.studio_view(&s);
            let name = format!("カメラ {}", s.cameras.len() + 1);
            self.world_ops("カメラを置く", vec![camera_op(None, &name, v.pose, 35.0, None)]);
        }
        let Some(id) = self.shot() else {
            self.unreal_ui(ui);
            self.window_ui(ui);
            return;
        };
        section(ui, "撮る");
        let mut look = self.studio.through.is_some();
        if ui.checkbox(&mut look, "カメラから見る").changed() {
            self.studio.through = look.then(|| id.clone());
        }
        self.print_ui(ui);
        self.camera_moves(ui, &s, &id);
        self.movie_ui(ui);
        self.unreal_ui(ui);
        self.window_ui(ui);
        section(ui, "まだできないこと");
        ui.label(
            RichText::new("界での被写界深度、モーションブラー、音、カット編集、動画をスマホへ送ることは未実装です。")
                .color(MUTED)
                .size(12.0),
        );
    }

    /// 撮るときに使うカメラ。
    pub fn shot(&self) -> Option<String> {
        let s = self.studio.state()?;
        match &self.studio.pick {
            Pick::Camera(id) if s.cameras.iter().any(|c| c.id == *id) => Some(id.clone()),
            _ => s.active_camera.clone(),
        }
    }

    pub fn take_still(&mut self, ctx: &egui::Context) {
        let (Some(id), Some(world), Some(o)) = (self.shot(), self.studio.id.clone(), &self.open) else { return };
        if !self.studio.can_print() || self.production_pending {
            self.say("再生を止め、編集中の保存や生成の完了を待ってください", WARN);
            return;
        }
        if self.studio.print.finish == crate::production::Finish::Film {
            self.start_print(&id, true);
            return;
        }
        let (p, store) = (self.studio.still(&world, &id), o.store.clone());
        self.production_pending = true;
        self.background(ctx, move |k| {
            Msg::Production(
                store.root().to_path_buf(),
                Some(k.capture_world(&store, &p).map(|(v, _)| {
                    let warning = v["warnings"].as_array().and_then(|x| x.first()).and_then(|x| x.as_str());
                    (format!("静止画を {} に保存しました　{}", v["path"].as_str().unwrap_or(""), warning.unwrap_or("")), warning.is_some())
                })),
            )
        });
    }

    pub fn world_duration(&self) -> f32 {
        self.studio.loaded.as_ref().map_or(0.0, |l| l.state.duration())
    }

    /// 世界を窓に出せない理由。
    pub fn window_blocked(&self) -> Option<&'static str> {
        let Some(s) = self.studio.state().filter(|_| self.studio.loaded.is_some()) else {
            return Some("「世界」で世界を開くと使えます");
        };
        if !self.phone.on {
            Some("先に「スマホへ送る」で宛先を設定してください")
        } else if s.cameras.is_empty() {
            Some("先に「撮影」で、立つ場所へカメラを置いてください")
        } else if self.phone.busy || self.studio.busy || self.studio.draft.is_some() {
            Some("進んでいる処理が終わるのを待っています")
        } else {
            None
        }
    }

    /// 世界をスマホで見回せるようにする。出すのは人だけ (INV-018)。
    pub fn window_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "スマホの窓");
        let why = self.window_blocked();
        let b = ui.add_enabled(why.is_none(), egui::Button::new("スマホの窓に出す"));
        if b.on_hover_text("カメラの場所ごとに全周を描いて送り、人が外すまで棚に置く。送るのは画像と名前だけ").clicked()
        {
            self.run(&ui.ctx().clone(), crate::commands::Cmd::Window);
        }
        if self.phone.showing {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("描いて送っています").color(MUTED).size(12.0));
            });
        } else if let Some(why) = why {
            ui.label(RichText::new(why).color(MUTED).size(12.0));
        }
    }

    // ---- 右 ----

    pub fn world_inspector(&mut self, ui: &mut egui::Ui) {
        let Some(s) = self.studio.state().cloned() else {
            section(ui, "選んだもの");
            ui.label(RichText::new("世界を開くと、選んだものの設定がここに出ます。").color(MUTED));
            return;
        };
        match self.studio.pick.clone() {
            Pick::Sky => self.sky_ui(ui, s),
            Pick::Terrain => self.terrain_ui(ui, s),
            Pick::Node(id) => self.node_ui(ui, s, &id),
            Pick::Road(id) => self.road_ui(ui, s, &id),
            Pick::Scatter(id) => self.scatter_ui(ui, s, &id),
            Pick::Light(id) => self.light_ui(ui, s, &id),
            Pick::Camera(id) => self.camera_ui(ui, s, &id),
        }
    }

    fn sky_ui(&mut self, ui: &mut egui::Ui, mut s: WorldState) {
        section(ui, "空と太陽");
        if ui.button("風・重力・降雪…").clicked() {
            self.studio.effects = Some(crate::motion::EffectsTab::Weather);
        }
        let e = &mut s.environment;
        let mut t = Touch::default();
        let mut by_time = e.time.is_some();
        if ui.checkbox(&mut by_time, "時刻から決める").changed() {
            let [up, side] = e.sun();
            (e.sun_elevation_deg, e.sun_azimuth_deg) = (up.max(-10.0), side);
            e.time = by_time.then_some(SunTime { latitude_deg: 36.0, day_of_year: 355, hour: 14.0 });
            t.all();
        }
        if let Some(c) = &mut e.time {
            t.slide(ui, "時刻", &mut c.hour, 0.0..=24.0, " 時");
            let mut day = c.day_of_year as f32;
            t.slide(ui, "日 (1〜365)", &mut day, 1.0..=365.0, "");
            c.day_of_year = day.round() as u32;
            t.slide(ui, "緯度", &mut c.latitude_deg, -66.0..=66.0, "°");
        } else {
            t.slide(ui, "高度", &mut e.sun_elevation_deg, -10.0..=90.0, "°");
            t.slide(ui, "方位", &mut e.sun_azimuth_deg, -180.0..=180.0, "°");
        }
        t.slide(ui, "太陽の強さ", &mut e.sun_intensity, 0.0..=2.0, "");
        t.slide(ui, "空の強さ", &mut e.sky_intensity, 0.0..=4.0, "");
        t.slide(ui, "塵の量", &mut e.aerosol, 0.0..=10.0, "");
        section(ui, "見え方");
        t.slide(ui, "露出", &mut e.exposure_ev, -4.0..=8.0, " EV");
        let mut haze = e.haze.is_some();
        if ui.checkbox(&mut haze, "霞").changed() {
            e.haze = haze.then_some(Haze { visibility_km: 20.0, height_m: 500.0 });
            t.all();
        }
        if let Some(h) = &mut e.haze {
            t.slide(ui, "見通し", &mut h.visibility_km, 0.2..=100.0, " km");
            t.slide(ui, "霞の高さ", &mut h.height_m, 20.0..=3000.0, " m");
        }
        if let Some(h) = &mut e.hdri {
            section(ui, "HDRI");
            for (m, name) in [(HdriMode::Lighting, "照明と反射に使う"), (HdriMode::Backdrop, "背景に見えるだけ")] {
                if ui.radio_value(&mut h.mode, m, name).changed() {
                    t.all();
                }
            }
            t.slide(ui, "向き", &mut h.rotation_deg, -180.0..=180.0, "°");
            t.slide(ui, "強さ", &mut h.intensity, 0.0..=4.0, "");
        }
        let mut drop = false;
        ui.horizontal(|ui| {
            if ui.button("HDRI を選ぶ…").on_hover_text("横縦 2:1 の .hdr を複製して使う").clicked() {
                self.choose_hdri(ui.ctx());
            }
            drop = s.environment.hdri.is_some() && ui.button("HDRI を外す").clicked();
        });
        if drop {
            s.environment.hdri = None;
            t.all();
        }
        if let Some(l) = &self.studio.loaded {
            section(ui, "いまの光 (kW/m²)");
            let a = &l.frame.atmosphere;
            let lum = |c: [f32; 3]| kai_core::geom::compare::luminance(c);
            ui.label(format!("直達 {:.3}　空から {:.3}", lum(a.sun.irradiance), lum(a.light_source.irradiance_up())));
        }
        self.tweak("空と太陽を変更", t.0, t.1, s, |d| WorldOp::SetEnvironment {
            environment: match serde_json::to_value(&d.environment) {
                Ok(serde_json::Value::Object(mut m)) => {
                    // 省かれた項目は、外したことを伝える
                    for k in ["time", "hdri", "haze"] {
                        m.entry(k).or_insert(serde_json::Value::Null);
                    }
                    m
                }
                _ => Default::default(),
            },
        });
    }

    fn choose_hdri(&mut self, ctx: &egui::Context) {
        let Some(o) = &self.open else { return };
        let (store, id) = (o.store.clone(), self.studio.id.clone().unwrap_or_default());
        self.background(ctx, move |k| {
            let Some(p) = rfd::FileDialog::new().add_filter("HDRI", &["hdr"]).pick_file() else { return Msg::Nothing };
            Msg::Done((|| {
                let rel = k.copy_into_imports(&store, &p)?;
                let r = k.import_resource(&store, &rel)?;
                let base = k.world(&store, &id)?.0.generation;
                let edit = Edit { label: "HDRI を使う".into(), origin: "ui".into(), base_generation: Some(base), ..Default::default() };
                let environment =
                    serde_json::json!({"hdri": {"resource": r["resource"], "mode": "lighting"}}).as_object().cloned().unwrap_or_default();
                k.edit_world(&store, &edit, &id, &[WorldOp::SetEnvironment { environment }])?;
                Ok("HDRI を照明に使っています".into())
            })())
        });
    }

    fn terrain_ui(&mut self, ui: &mut egui::Ui, mut s: WorldState) {
        section(ui, "地形");
        let Some(t) = &mut s.terrain else {
            ui.label(RichText::new("地形はまだありません。高さ 0 の面に置かれます。").color(MUTED));
            return;
        };
        let mut c = Touch::default();
        egui::ComboBox::from_id_salt("relief")
            .selected_text(match t.relief {
                Relief::Flat => "平地",
                Relief::Slope { .. } => "斜面",
                Relief::Mountains { .. } => "谷と山",
                Relief::HeightMap { .. } => "高さマップ",
            })
            .show_ui(ui, |ui| {
                let Relief::Mountains { .. } = valley().relief else { return };
                for (name, r) in [
                    ("平地", Relief::Flat),
                    ("斜面", Relief::Slope { grade_percent: 8.0, direction_deg: 0.0 }),
                    ("谷と山", valley().relief),
                ] {
                    let here = std::mem::discriminant(&t.relief) == std::mem::discriminant(&r);
                    if ui.selectable_label(here, name).clicked() && !here {
                        t.relief = r;
                        if !matches!(t.relief, Relief::Flat | Relief::Slope { .. }) {
                            t.generator = 1;
                        }
                        c.all();
                    }
                }
            });
        let mut seed = t.seed;
        let r = ui.horizontal(|ui| {
            ui.label("seed");
            ui.add(DragValue::new(&mut seed).speed(0.2))
        });
        c.of(&r.inner);
        t.seed = seed;
        match &mut t.relief {
            Relief::Mountains { height_m, feature_m, valley_m, rolling_m } => {
                c.slide(ui, "山の高さ", height_m, 0.0..=2000.0, " m");
                c.slide(ui, "山の広さ", feature_m, 50.0..=3000.0, " m");
                c.slide(ui, "谷の幅", valley_m, 0.0..=500.0, " m");
                c.slide(ui, "谷の起伏", rolling_m, 0.0..=40.0, " m");
            }
            Relief::Slope { grade_percent, direction_deg } => {
                c.slide(ui, "勾配", grade_percent, -60.0..=60.0, " %");
                c.slide(ui, "向き", direction_deg, -180.0..=180.0, "°");
            }
            Relief::HeightMap { low_m, high_m, .. } => {
                c.slide(ui, "低い所", low_m, -500.0..=2000.0, " m");
                c.slide(ui, "高い所", high_m, -500.0..=4000.0, " m");
                if *high_m <= *low_m {
                    *high_m = *low_m + 1.0;
                }
            }
            Relief::Flat => {}
        }
        c.slide(ui, "1 辺", &mut t.size_m, 50.0..=8000.0, " m");
        section(ui, "地表");
        if matches!(t.relief, Relief::Flat | Relief::Slope { .. }) {
            let mut detail = t.generator == 2;
            if ui.checkbox(&mut detail, "外側にも細かな凹凸").changed() {
                t.generator = if detail { 2 } else { 1 };
                c.all();
            }
        }
        c.slide(ui, "雪", &mut t.surface.snow, 0.0..=1.0, "");
        c.slide(ui, "雪の増える高さ", &mut t.surface.snow_line_m, -200.0..=2000.0, " m");
        c.slide(ui, "岩の出る傾き", &mut t.surface.rock_slope_deg, 5.0..=80.0, "°");
        for (name, v) in [("土", &mut t.surface.soil), ("岩", &mut t.surface.rock), ("雪", &mut t.surface.snow_color)] {
            ui.horizontal(|ui| {
                c.of(&ui.color_edit_button_rgb(v));
                ui.label(name);
            });
        }
        ui.label(RichText::new("作り直しに 1〜2 秒かかります。").color(MUTED).size(11.5));
        let gone = ui.button(RichText::new("地形を外す").color(BAD)).clicked();
        // 色の窓は離れた所にあるので、手を離したら確定する
        let settled = self.studio.draft.is_some() && !ui.input(|i| i.pointer.any_down()) && !ui.ctx().egui_wants_keyboard_input();
        self.tweak_slow("地形を変更", c.0, c.1 || settled, s, |d| WorldOp::SetTerrain {
            terrain: d.terrain.clone().expect("terrain"),
        });
        if gone {
            self.world_ops("地形を外す", vec![WorldOp::ClearTerrain {}]);
        }
    }

    /// 作り直しの重いもの。動かしている間は見え方を変えず、離したときに 1 度だけ作る。
    fn tweak_slow(&mut self, label: &str, changed: bool, done: bool, next: WorldState, op: impl FnOnce(&WorldState) -> WorldOp) {
        self.tweak(label, changed, done && self.studio.queue.is_empty() && !self.studio.busy, next, op);
        self.studio.stale = false;
    }

    fn node_ui(&mut self, ui: &mut egui::Ui, s: WorldState, id: &str) {
        let Some(n) = s.nodes.iter().find(|n| n.id == id).cloned() else { return };
        section(ui, "名前");
        let mut name = self.names.get(id).cloned().unwrap_or(n.name.clone());
        let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY));
        if r.changed() {
            self.names.insert(id.into(), name.clone());
        }
        if r.lost_focus() {
            self.names.remove(id);
            if name != n.name {
                self.world_ops("名前を変更", vec![update(id, |u| u.name = Some(name))]);
            }
        }
        section(ui, "位置 (m)・回転 (度)・拡大");
        let time = self.studio.sample_time();
        // 動きの途中なら、その時刻に見えている姿勢を出し、同じ時刻に書く
        let now = pose_at(n.transform, &n.keyframes, time);
        let mut t = self.studio.moved.as_ref().filter(|m| m.0 == id).map_or(now, |m| m.1);
        let mut e = t.euler_deg();
        let a = xyz(ui, "位置", &mut t.translation, 0.02, "");
        let b = xyz(ui, "回転", &mut e, 0.5, "");
        let c = xyz(ui, "拡大", &mut t.scale, 0.01, "");
        if b.0 {
            t.set_euler_deg(e);
        }
        if a.0 || b.0 || c.0 {
            self.studio.moved = Some((id.into(), t));
        }
        if (a.1 || b.1 || c.1) && t != now {
            self.world_ops("位置・回転・拡大を変更", vec![pose_op(&n, t, time)]);
        }
        if let Some(l) = &self.studio.loaded
            && n.parent.is_none()
        {
            let p = l.land.ground.probe(t.translation[0], t.translation[2]);
            ui.label(
                RichText::new(format!(
                    "この場所の地面: 高さ {:.2} m　傾き {:.1}°{}",
                    p.height_m,
                    p.slope_deg,
                    if p.road.is_some() { "　道路の上" } else { "" }
                ))
                .color(MUTED)
                .size(12.0),
            );
            let still = !in_motion(&n.keyframes, time);
            ui.horizontal(|ui| {
                for (text, how) in [("地面に載せる", Snap::Ground), ("傾きにも合わせる", Snap::Align)] {
                    if ui
                        .add_enabled(still, egui::Button::new(text))
                        .on_disabled_hover_text("動きの途中では使えません。原形に戻してください")
                        .clicked()
                    {
                        let mut at = t;
                        at.translation[1] = 0.0;
                        self.world_ops("接地", vec![place_op(id, at, Some(how))]);
                    }
                }
            });
        }
        if let (Some(asset), Some(rev)) = (&n.asset, &n.revision) {
            section(ui, "使っている版 (固定)");
            let mut revs = self.open.as_ref().and_then(|o| o.revisions.get(asset).cloned()).unwrap_or_default();
            if !revs.iter().any(|r| r.id == *rev)
                && let Some(r) = self.studio.loaded.as_ref().and_then(|l| l.pinned.get(rev))
            {
                revs.push(r.clone());
            }
            let here = revs.iter().find(|r| r.id == *rev);
            let mut to = None;
            egui::ComboBox::from_id_salt("pin")
                .width(220.0)
                .selected_text(here.map_or("?".into(), |r| format!("r{} {}", r.number, r.note)))
                .show_ui(ui, |ui| {
                    for r in revs.iter().rev() {
                        if ui.selectable_label(r.id == *rev, format!("r{} {}", r.number, r.note)).clicked() && r.id != *rev {
                            to = Some(r.id.clone());
                        }
                    }
                });
            let newest = self.open.as_ref().and_then(|o| o.asset(asset)).map(|a| a.current.clone()).filter(|c| c != rev);
            if let Some(c) = newest {
                ui.label(RichText::new("造形では、別の版を使っています。").color(WARN).size(12.0));
                if ui.button("造形の版に合わせる").clicked() {
                    to = Some(c);
                }
            }
            if let Some(r) = to {
                self.world_ops("版を替える", vec![update(id, |u| u.revision = Some(r))]);
            }
            section(ui, "材質 (この場所だけ)");
            let base: Vec<_> = here.map(|r| r.measurement.materials.clone()).unwrap_or_default();
            let mut next = n.materials.clone();
            let mut t = Touch::default();
            for m in &base {
                let at = next.iter().position(|x| x.name == m.name);
                egui::CollapsingHeader::new(format!("{}{}", m.name, if at.is_some() { "　(差し替え中)" } else { "" }))
                    .id_salt((id, &m.name))
                    .show(ui, |ui| match at {
                        None => {
                            if ui.button("差し替える").clicked() {
                                next.push(m.clone());
                                t.all();
                            }
                        }
                        Some(i) => {
                            let (c, d) = material_ui(ui, &mut next[i]);
                            t.0 |= c;
                            t.1 |= d;
                            t.slide(ui, "クリアコート", &mut next[i].clearcoat, 0.0..=1.0, "");
                            t.slide(ui, "コートの粗さ", &mut next[i].clearcoat_roughness, 0.0..=1.0, "");
                            if ui.button("モデルの材質に戻す").clicked() {
                                next.remove(i);
                                t.all();
                            }
                        }
                    });
            }
            let settled = self.studio.draft.is_some()
                && !t.0
                && !ui.input(|i| i.pointer.any_down())
                && !self.studio.busy
                && self.studio.queue.is_empty();
            let mut w = s;
            if let Some(x) = w.nodes.iter_mut().find(|x| x.id == id) {
                x.materials = next;
            }
            let id = id.to_string();
            self.tweak("材質を変更", t.0, t.1 || settled, w, move |d| {
                let m = d.nodes.iter().find(|n| n.id == id).map(|n| n.materials.clone()).unwrap_or_default();
                update(&id, |u| u.materials = Some(m))
            });
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button("複製").clicked() {
                self.world_ops("複製", vec![WorldOp::Duplicate { node_id: n.id.clone(), offset: [2.0, 0.0, 0.0] }]);
            }
            self.remove_button(ui, &n.id);
        });
    }

    fn remove_button(&mut self, ui: &mut egui::Ui, id: &str) {
        if ui
            .button(RichText::new("世界から外す").color(BAD))
            .on_hover_text("モデルと版は残ります。「元に戻す」で戻せます (Delete)")
            .clicked()
            && self.picked().as_deref() == Some(id)
        {
            self.run(&ui.ctx().clone(), crate::commands::Cmd::Remove);
        }
    }

    fn road_ui(&mut self, ui: &mut egui::Ui, mut s: WorldState, id: &str) {
        let Some(i) = s.roads.iter().position(|r| r.id == id) else { return };
        section(ui, "道路");
        let mut c = Touch::default();
        let r = &mut s.roads[i];
        ui.strong(&r.name);
        if let Some(p) = self.studio.loaded.as_ref().and_then(|l| l.land.ground.paths.get(i)) {
            ui.label(RichText::new(format!("長さ {:.0} m　最大勾配 {:.1}%", p.length(), p.max_grade_percent())).color(MUTED));
        }
        c.slide(ui, "幅", &mut r.road.width_m, 2.0..=20.0, " m");
        c.slide(ui, "路肩", &mut r.road.shoulder_m, 1.0..=60.0, " m");
        c.slide(ui, "残る雪", &mut r.road.snow, 0.0..=1.0, "");
        if ui.checkbox(&mut r.road.markings, "白線").changed() {
            c.all();
        }
        section(ui, "中心線が通る点 (x, z)");
        let mut cut = None;
        let many = r.road.points.len() > 2;
        for (k, p) in r.road.points.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("{}", k + 1));
                for v in p.iter_mut() {
                    c.of(&ui.add(DragValue::new(v).speed(0.5).max_decimals(1).suffix(" m")));
                }
                if many && ui.small_button("消す").clicked() {
                    cut = Some(k);
                }
            });
        }
        if let Some(k) = cut {
            r.road.points.remove(k);
            c.all();
        }
        if ui.button("先へ延ばす").clicked() {
            let n = r.road.points.len();
            let ([ax, az], [bx, bz]) = (r.road.points[n - 2], r.road.points[n - 1]);
            r.road.points.push([bx * 2.0 - ax, bz * 2.0 - az]);
            c.all();
        }
        let key = id.to_string();
        self.tweak_slow("道路を変更", c.0, c.1, s, move |d| {
            let r = d.roads.iter().find(|r| r.id == key).expect("road").clone();
            WorldOp::SetRoad { id: Some(r.id), name: r.name, road: r.road }
        });
        self.remove_button(ui, id);
    }

    fn scatter_ui(&mut self, ui: &mut egui::Ui, mut s: WorldState, id: &str) {
        let Some(r) = s.scatters.iter_mut().find(|r| r.id == id) else { return };
        section(ui, "散布");
        ui.strong(&r.name);
        let placed = self.studio.loaded.as_ref().map(|l| l.frame.batches.iter().flat_map(|b| &b.owners).filter(|o| *o == id).count());
        ui.label(RichText::new(format!("置いた数 {}", placed.unwrap_or(0))).color(MUTED));
        let mut c = Touch::default();
        if ui.checkbox(&mut r.visible, "表示").changed() {
            c.all();
        }
        let x = &mut r.rules;
        let mut seed = x.seed;
        ui.horizontal(|ui| {
            ui.label("seed");
            c.of(&ui.add(DragValue::new(&mut seed).speed(0.2)));
        });
        x.seed = seed;
        c.slide(ui, "間隔", &mut x.spacing_m, 0.2..=60.0, " m");
        let mut count = x.max_count as f32;
        c.slide(ui, "数の上限", &mut count, 1.0..=20_000.0, "");
        x.max_count = count as usize;
        c.slide(ui, "広さ x", &mut x.size[0], 5.0..=4000.0, " m");
        c.slide(ui, "広さ z", &mut x.size[1], 5.0..=4000.0, " m");
        c.slide(ui, "群れ", &mut x.clump, 0.0..=1.0, "");
        c.slide(ui, "置ける傾き", &mut x.slope_deg[1], 0.0..=90.0, "°");
        c.slide(ui, "道路からの距離", &mut x.road_distance_m[0], -5.0..=200.0, " m");
        x.road_distance_m[1] = x.road_distance_m[1].max(x.road_distance_m[0]);
        c.slide(ui, "最小の大きさ", &mut x.scale[0], 0.1..=3.0, " 倍");
        c.slide(ui, "最大の大きさ", &mut x.scale[1], 0.1..=3.0, " 倍");
        x.scale[1] = x.scale[1].max(x.scale[0]);
        c.slide(ui, "斜面に合わせる", &mut x.align, 0.0..=1.0, "");
        let key = id.to_string();
        self.tweak("散布を変更", c.0, c.1, s, move |d| {
            let r = d.scatters.iter().find(|r| r.id == key).expect("scatter").clone();
            WorldOp::SetScatter {
                id: Some(r.id),
                name: r.name,
                asset_id: r.asset_id,
                revision_id: Some(r.revision_id),
                visible: r.visible,
                rules: r.rules,
            }
        });
        self.remove_button(ui, id);
    }

    fn light_ui(&mut self, ui: &mut egui::Ui, mut s: WorldState, id: &str) {
        let Some(l) = s.lights.iter_mut().find(|l| l.id == id) else { return };
        section(ui, "ライト");
        let mut c = Touch::default();
        ui.horizontal(|ui| {
            for (k, name) in [(LightKind::Point, "点"), (LightKind::Spot, "スポット")] {
                if ui.radio_value(&mut l.kind, k, name).changed() {
                    c.all();
                }
            }
        });
        let (a, b) = xyz(ui, "位置", &mut l.location, 0.05, "");
        c.0 |= a;
        c.1 |= b;
        if l.kind == LightKind::Spot {
            let (a, b) = xyz(ui, "向き", &mut l.direction, 0.02, "");
            c.0 |= a;
            c.1 |= b;
            c.slide(ui, "角度", &mut l.cone_deg, 1.0..=170.0, "°");
        }
        c.slide(ui, "強さ", &mut l.power_w, 0.0..=20_000.0, " W");
        ui.horizontal(|ui| {
            c.of(&ui.color_edit_button_rgb(&mut l.color));
            ui.label("色");
        });
        ui.label(RichText::new("表示中で光を出す先頭 8 灯に影が付きます。").color(MUTED).size(12.0));
        let settled =
            self.studio.draft.is_some() && !c.0 && !ui.input(|i| i.pointer.any_down()) && !self.studio.busy && self.studio.queue.is_empty();
        let key = id.to_string();
        self.tweak("ライトを変更", c.0, c.1 || settled, s, move |d| WorldOp::SetLight {
            light: d.lights.iter().find(|l| l.id == key).expect("light").clone(),
        });
        self.remove_button(ui, id);
    }

    fn camera_ui(&mut self, ui: &mut egui::Ui, mut s: WorldState, id: &str) {
        let Some(c) = s.cameras.iter_mut().find(|c| c.id == id) else { return };
        section(ui, "撮影用カメラ");
        ui.strong(&c.name);
        let mut t = Touch::default();
        t.slide(ui, "焦点距離", &mut c.focal_length_mm, 10.0..=300.0, " mm");
        ui.label(
            RichText::new(format!("縦の画角 {:.1}°　センサーの高さ {:.0} mm", c.yfov().to_degrees(), c.sensor_height_mm))
                .color(MUTED)
                .size(12.0),
        );
        let time = self.studio.sample_time();
        let mut pose = pose_at(c.transform, &c.keyframes, time);
        let (a, b) = xyz(ui, "位置", &mut pose.translation, 0.05, "");
        let mut e = pose.euler_deg();
        let (x, y) = xyz(ui, "向き", &mut e, 0.5, "");
        if x {
            pose.set_euler_deg(e);
        }
        if a || x {
            set_pose(&mut c.transform, &mut c.keyframes, time, pose);
        }
        t.0 |= a || x;
        t.1 |= b || y;
        let mut own = c.exposure_ev.is_some();
        if ui.checkbox(&mut own, "このカメラだけの露出").changed() {
            c.exposure_ev = own.then_some(s.environment.exposure_ev);
            t.all();
        }
        if let Some(v) = &mut c.exposure_ev {
            t.slide(ui, "露出", v, -4.0..=8.0, " EV");
        }
        let c = c.clone();
        let active = s.active_camera.as_deref() == Some(id);
        let key = id.to_string();
        self.tweak("カメラを変更", t.0, t.1, s.clone(), move |d| {
            keep_camera(d.cameras.iter().find(|c| c.id == key).expect("camera"))
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("いまの視点に合わせる").clicked() {
                self.studio.through = None;
                let (_, rotation, translation) = self.studio_view(&s).pose.to_scale_rotation_translation();
                let pose = Transform { translation: translation.to_array(), rotation: rotation.to_array(), scale: [1.0; 3] };
                let mut next = c.clone();
                set_pose(&mut next.transform, &mut next.keyframes, time, pose);
                self.world_ops("カメラを動かす", vec![keep_camera(&next)]);
            }
            if ui.add_enabled(!active, egui::Button::new("このカメラを使う")).clicked() {
                self.world_ops("カメラを切り替え", vec![WorldOp::UseCamera { camera_id: c.id.clone() }]);
            }
        });
        self.remove_button(ui, id);
    }

    // ---- 中央 ----

    fn target_on_ground(&self) -> Vec3 {
        let mut t = self.view.camera.target;
        if let Some(l) = &self.studio.loaded {
            t.y = l.land.ground.height(t.x, t.z);
        }
        t
    }

    fn studio_view(&self, s: &WorldState) -> View {
        if let Some(c) = self.studio.through.as_ref().and_then(|id| s.cameras.iter().find(|c| c.id == *id)) {
            return c.view(self.studio.sample_time(), s.environment.exposure_ev);
        }
        let c = &self.view.camera;
        View {
            pose: Mat4::from_cols(c.right().extend(0.0), c.up().extend(0.0), c.back().extend(0.0), c.eye().extend(1.0)),
            yfov: c.fov,
            near: 0.1,
            exposure_ev: s.environment.exposure_ev,
        }
    }

    pub fn draw_world(&mut self, ui: &egui::Ui, r: &egui::Response, size: [u32; 2]) {
        let aspect = size[0] as f32 / size[1] as f32;
        let Some(s) = self.studio.state().cloned() else { return };
        // 視点を動かしたら、カメラからの表示をやめて、そこから続ける
        let drag = r.dragged_by(PointerButton::Secondary)
            || r.dragged_by(PointerButton::Middle)
            || (r.dragged_by(PointerButton::Primary) && self.view.mode == Mode::Select);
        if self.studio.through.is_some() && (drag || (r.hovered() && ui.input(|i| i.smooth_scroll_delta().y != 0.0))) {
            let v = self.studio_view(&s);
            self.view.camera = orbit_from(&v, self.view.camera.distance);
            self.studio.through = None;
        }
        if std::mem::take(&mut self.studio.fit)
            && let Some(l) = &self.studio.loaded
        {
            // 初めて開いたら、使用中のカメラか、置いたものの全体から始める
            if let Ok(c) = l.state.camera(None) {
                self.view.camera = orbit_from(&c.view(None, 0.0), 12.0);
            } else if let Some(b) = near_things(&l.frame, &l.state) {
                self.view.camera.fit(&b, aspect);
            } else {
                self.view.camera = Camera {
                    target: Vec3::new(0.0, l.land.ground.height(0.0, 0.0) + 1.0, 0.0),
                    distance: 20.0,
                    pitch: 0.25,
                    ..Default::default()
                };
            }
        }
        if std::mem::take(&mut self.view.fit)
            && let Some(l) = &self.studio.loaded
        {
            let shown = self.studio.shown();
            let one = match &self.studio.pick {
                Pick::Node(id) => shown.as_ref().unwrap_or(&l.frame).batches.iter().find_map(|b| {
                    b.owners.iter().position(|o| o == id).and_then(|i| kai_core::geom::measure::model_bounds(&b.model, b.worlds[i]))
                }),
                _ => None,
            };
            if let Some(b) = one.or_else(|| near_things(&l.frame, &l.state)) {
                self.view.camera.fit(&b, aspect);
                self.studio.through = None;
            }
        }
        // 地面の下へ潜らない
        if let Some(l) = &self.studio.loaded
            && self.studio.through.is_none()
        {
            let e = self.view.camera.eye();
            let low = l.land.ground.height(e.x, e.z) + 0.15 - e.y;
            if low > 0.0 {
                self.view.camera.target.y += low;
            }
        }
        let view = self.studio_view(&s);
        self.pick_world(ui, r, &s, &view, aspect);

        let Some(mut now) = self.studio.shown() else { return };
        now.exposure_ev = s.environment.exposure_ev;
        now.haze = s.environment.haze;
        self.studio.problems = self.view.renderer.render_world(&WorldScene { frame: &now, view, quality: self.studio.quality });
        // 映り込みと空の見え方は、少しずつ新しくなる。そろうまで描き直す
        if self.view.renderer.stats.reflections_waiting + self.view.renderer.stats.open_waiting > 0 {
            ui.ctx().request_repaint();
        }
    }

    /// 選んだものの枠と、置いてあるカメラ・ライトの印。
    pub fn world_marks(&self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(s) = self.studio.state() else { return };
        let view = self.studio_view(s);
        let aspect = rect.width() / rect.height();
        let to = |p: Vec3| -> Option<egui::Pos2> {
            let q = view.pose.inverse().transform_point3(p);
            let ty = (view.yfov * 0.5).tan();
            (q.z < -0.05).then(|| {
                egui::pos2(
                    rect.center().x + q.x / -q.z / (ty * aspect) * rect.width() * 0.5,
                    rect.center().y - q.y / -q.z / ty * rect.height() * 0.5,
                )
            })
        };
        let paint = ui.painter().with_clip_rect(rect);
        if let Pick::Node(id) = &self.studio.pick {
            for b in self.studio.shown().iter().flat_map(|f| &f.batches) {
                let Some(i) = b.owners.iter().position(|o| o == id) else { continue };
                let world = b.worlds[i];
                let Some(b) = kai_core::geom::measure::model_bounds(&b.model, Mat4::IDENTITY) else { continue };
                let c = b.corners().map(|c| to(world.transform_point3(c)));
                for (i, j) in [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)] {
                    if let (Some(a), Some(b)) = (c[i], c[j]) {
                        paint.line_segment([a, b], (1.2, ACCENT.gamma_multiply(0.8)));
                    }
                }
            }
        }
        if self.studio.through.is_some() {
            return;
        }
        let mark = |p: [f32; 3], text: &str, on: bool| {
            if let Some(at) = to(p.into()) {
                let c = if on { ACCENT } else { Color32::from_rgb(235, 200, 120) };
                paint.circle_stroke(at, 5.0, (1.6, c));
                paint.text(at + egui::vec2(9.0, 0.0), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(12.0), c);
            }
        };
        for c in &s.cameras {
            mark(c.transform.translation, &c.name, self.studio.pick == Pick::Camera(c.id.clone()));
        }
        for c in &s.lights {
            mark(c.location, &c.name, self.studio.pick == Pick::Light(c.id.clone()));
        }
    }

    fn pick_world(&mut self, ui: &egui::Ui, r: &egui::Response, s: &WorldState, view: &View, aspect: f32) {
        let Some(l) = &self.studio.loaded else { return };
        let ray = |p: egui::Pos2| {
            let (x, y) = ((p.x - r.rect.left()) / r.rect.width() * 2.0 - 1.0, 1.0 - (p.y - r.rect.top()) / r.rect.height() * 2.0);
            let ty = (view.yfov * 0.5).tan();
            (view.pose.w_axis.truncate(), view.pose.transform_vector3(Vec3::new(x * ty * aspect, y * ty, -1.0)).normalize())
        };
        // 見えている所で選ぶ。要るときだけ作る
        let shown = if r.clicked() || r.secondary_clicked() || r.drag_started() { self.studio.shown() } else { None };
        let hit = |p: egui::Pos2| -> Option<(String, Vec3)> {
            let (from, dir) = ray(p);
            let mut best: Option<(f32, &str)> = None;
            for b in &shown.as_ref()?.batches {
                if b.is_particle() {
                    continue;
                }
                let Some(o) = kai_core::geom::measure::model_bounds(&b.model, Mat4::IDENTITY) else { continue };
                for (w, owner) in b.worlds.iter().zip(&b.owners) {
                    // 外接球に当たらないものは、三角形まで調べない
                    let c = w.transform_point3(o.center()) - from;
                    let radius = o.radius() * w.x_axis.length().max(w.y_axis.length()).max(w.z_axis.length());
                    if (c - dir * c.dot(dir)).length() > radius || c.dot(dir) < -radius {
                        continue;
                    }
                    if let Some(t) = pick::raycast(&b.model, *w, from, dir)
                        && best.is_none_or(|x| t < x.0)
                    {
                        best = Some((t, owner));
                    }
                }
            }
            best.map(|(t, o)| (o.to_string(), from + dir * t))
        };
        if (r.clicked() || r.secondary_clicked())
            && let Some(p) = r.interact_pointer_pos()
        {
            self.studio.pick = match hit(p) {
                Some((o, _)) if s.nodes.iter().any(|n| n.id == o) => Pick::Node(o),
                Some((o, _)) if s.scatters.iter().any(|n| n.id == o) => Pick::Scatter(o),
                Some((_, at)) => l.land.ground.probe(at.x, at.z).road.map_or(Pick::Terrain, |i| Pick::Road(s.roads[i].id.clone())),
                None => Pick::Sky,
            };
        }
        if self.view.mode != Mode::Move {
            return;
        }
        if r.drag_started_by(PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
            && let Some((id, at)) = hit(p)
            && let Some(n) = s.nodes.iter().find(|n| n.id == id && n.parent.is_none())
        {
            self.studio.pick = Pick::Node(id.clone());
            // 動いている物は、いま見えている姿勢から動かし始める
            self.studio.grab = Some((id, at, pose_at(n.transform, &n.keyframes, self.studio.sample_time())));
        }
        let Some((id, at, before)) = self.studio.grab.clone() else { return };
        if let Some(p) = r.interact_pointer_pos() {
            let (from, dir) = ray(p);
            if dir.y.abs() > 0.02 {
                let d = from + dir * ((at.y - from.y) / dir.y) - at;
                if d.length() < 500.0 {
                    let mut t = before;
                    let g = &l.land.ground;
                    // 地面からの高さを保ったまま、地形に沿って動かす
                    let lift = before.translation[1] - g.height(before.translation[0], before.translation[2]);
                    t.translation[0] += d.x;
                    t.translation[2] += d.z;
                    t.translation[1] = g.height(t.translation[0], t.translation[2]) + lift;
                    self.studio.moved = Some((id.clone(), t));
                }
            }
        }
        if r.drag_stopped() {
            self.studio.grab = None;
            if let Some((_, t)) = self.studio.moved.clone()
                && t != before
                && let Some(n) = s.nodes.iter().find(|n| n.id == id)
            {
                self.world_ops("移動", vec![pose_op(n, t, self.studio.sample_time())]);
            }
        }
    }

    // ---- 下と窓 ----

    pub fn world_motion(&mut self, ui: &mut egui::Ui) {
        self.transport(ui);
        let Some(s) = self.studio.state().cloned() else { return };
        let time = self.studio.time;
        match self.studio.pick.clone() {
            Pick::Node(id) => {
                let Some(n) = s.nodes.iter().find(|n| n.id == id) else { return };
                let cut = crate::motion::key_strip(ui, &n.keyframes, &mut self.studio.time, &mut self.studio.playing);
                let mut keys: Vec<KeyArg> = n.keyframes.iter().map(key_of).collect();
                let library = ui.make_persistent_id(("motion_library", &id));
                let mut open = ui.data(|d| d.get_temp::<bool>(library).unwrap_or(false));
                let mut reveal = false;
                ui.horizontal_wrapped(|ui| {
                    if ui.toggle_value(&mut open, "動きのライブラリ").changed() {
                        ui.data_mut(|d| d.insert_temp(library, open));
                        reveal = open;
                    }
                    if ui.button(format!("{time:.2} 秒に、いまの姿勢を記録")).clicked() {
                        keys.push(key_of(&Keyframe {
                            time,
                            transform: pose_at(n.transform, &n.keyframes, self.studio.sample_time()),
                            ease: Ease::Linear,
                        }));
                        self.world_ops("動きを記録", vec![update(&id, |u| u.keyframes = Some(keys.clone()))]);
                    }
                    if let Some(e) = self.key_tools(ui, &n.keyframes) {
                        keys.iter_mut().for_each(|k| k.ease = turned(k.ease, e));
                        self.world_ops("動きの出入りを変更", vec![update(&id, |u| u.keyframes = Some(keys.clone()))]);
                    }
                    self.contact_ui(ui, n);
                    if let Some(i) = cut {
                        keys.remove(i);
                        self.world_ops("動きを変更", vec![update(&id, |u| u.keyframes = Some(keys.clone()))]);
                    }
                });
                if open {
                    let form = ui.scope(|ui| self.motion_form(ui, &s, n));
                    if reveal {
                        form.response.scroll_to_me(None);
                    }
                }
            }
            Pick::Camera(id) => {
                let Some(c) = s.cameras.iter().find(|c| c.id == id) else { return };
                if let Some(i) = crate::motion::key_strip(ui, &c.keyframes, &mut self.studio.time, &mut self.studio.playing) {
                    let mut next = c.clone();
                    next.keyframes.remove(i);
                    self.world_ops("カメラの動きを変更", vec![keep_camera(&next)]);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button(format!("{time:.2} 秒に、いまの視点を記録")).clicked() {
                        let mut next = c.clone();
                        let (_, rotation, translation) = self.studio_view(&s).pose.to_scale_rotation_translation();
                        next.keyframes.push(kai_core::geom::Keyframe {
                            time,
                            transform: Transform { translation: translation.to_array(), rotation: rotation.to_array(), scale: [1.0; 3] },
                            ease: ease_at(&c.keyframes, time),
                        });
                        self.world_ops("カメラの動きを記録", vec![keep_camera(&next)]);
                    }
                    if let Some(e) = self.key_tools(ui, &c.keyframes) {
                        let mut next = c.clone();
                        next.keyframes.iter_mut().for_each(|k| k.ease = turned(k.ease, e));
                        self.world_ops("動きの出入りを変更", vec![keep_camera(&next)]);
                    }
                });
            }
            _ => {
                ui.label(RichText::new("置いたものかカメラを選ぶと、動きを記録できます。").color(MUTED));
            }
        }
    }

    /// キーの間の移動と、出入りの切り替え。変えたときだけ、新しい進み方を返す。
    fn key_tools(&mut self, ui: &mut egui::Ui, keys: &[Keyframe]) -> Option<Ease> {
        if keys.is_empty() {
            return None;
        }
        let time = self.studio.time;
        let before = keys.iter().rfind(|k| k.time < time).map(|k| k.time);
        let after = keys.iter().find(|k| k.time > time).map(|k| k.time);
        for (name, to) in [("前のキーへ", before), ("次のキーへ", after)] {
            if ui.add_enabled(to.is_some(), egui::Button::new(name)).clicked() {
                self.studio.time = to.unwrap_or(time);
                self.studio.playing = false;
            }
        }
        let mut smooth = keys.iter().any(|k| !k.ease.is_linear());
        let r = ui.checkbox(&mut smooth, "滑らか").on_hover_text("この動きの全部のキーで、滑らかに出入りする");
        r.changed().then_some(if smooth { Ease::Smooth } else { Ease::Linear })
    }

    pub fn world_window(&mut self, ctx: &egui::Context) {
        self.effects_window(ctx);
        let Some(mut name) = self.studio.new_name.take() else { return };
        let (mut keep, mut go) = (true, false);
        egui::Window::new("新しい世界").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0]).show(
            ctx,
            |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut name).hint_text("名前").desired_width(320.0));
                if name.is_empty() {
                    r.request_focus();
                }
                go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.label(RichText::new("谷と山の地形、昼の空、カメラ 1 つから始めます。").color(MUTED).size(12.0));
                ui.horizontal(|ui| {
                    go |= ui.button("作る").clicked();
                    keep = !ui.button("やめる").clicked();
                });
            },
        );
        if go && let Some(o) = &self.open {
            let (store, title) = (o.store.clone(), name.trim().to_string());
            self.studio.busy = true;
            self.background(ctx, move |k| {
                let edit = Edit { label: format!("世界「{title}」を作成"), origin: "ui".into(), ..Default::default() };
                Msg::World(
                    (|| {
                        let made = k.create_world(&store, &edit, &title)?;
                        let first = Edit {
                            label: "最初の地形とカメラ".into(),
                            origin: "ui".into(),
                            base_generation: Some(made.generation),
                            ..Default::default()
                        };
                        let camera = WorldOp::SetCamera {
                            id: None,
                            name: "カメラ 1".into(),
                            location: [6.0, 4.0, 16.0],
                            rotation_deg: None,
                            look_at: Some([0.0, 1.5, 0.0]),
                            focal_length_mm: 35.0,
                            sensor_height_mm: 24.0,
                            near_m: 0.1,
                            exposure_ev: None,
                            keyframes: vec![],
                        };
                        k.edit_world(&store, &first, &made.world_id, &[WorldOp::SetTerrain { terrain: valley() }, camera])?;
                        Ok(format!("世界「{title}」を作りました"))
                    })()
                    .map_or_else(News::Failed, News::Made),
                )
            });
            self.studio.loaded = None;
            keep = false;
        }
        if keep {
            self.studio.new_name = Some(name);
        }
    }
}

/// 変わったか・手を離したか。
#[derive(Default)]
struct Touch(bool, bool);

impl Touch {
    fn all(&mut self) {
        (self.0, self.1) = (true, true);
    }
    fn of(&mut self, r: &egui::Response) {
        self.0 |= r.changed();
        self.1 |= r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged() && !r.has_focus());
    }
    fn slide(&mut self, ui: &mut egui::Ui, name: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str) {
        // 範囲の外の値 (AI が入れたもの) を、触らないうちに丸めない
        let r = ui.add(egui::Slider::new(v, range).text(name).suffix(suffix).max_decimals(2).clamping(egui::SliderClamping::Edits));
        self.of(&r);
    }
}

/// `Update` の、使う項目だけ。
#[derive(Default)]
struct Patch {
    name: Option<String>,
    visible: Option<bool>,
    revision: Option<String>,
    materials: Option<Vec<kai_core::geom::Material>>,
    keyframes: Option<Vec<KeyArg>>,
}

fn update(id: &str, f: impl FnOnce(&mut Patch)) -> WorldOp {
    let mut p = Patch::default();
    f(&mut p);
    WorldOp::Update {
        node_id: id.into(),
        name: p.name,
        location: None,
        rotation_deg: None,
        scale: None,
        snap: None,
        visible: p.visible,
        parent: None,
        clear_parent: false,
        revision_id: p.revision,
        materials: p.materials,
        keyframes: p.keyframes,
    }
}

/// 原形と、動きの時刻を明示した姿勢を区別する。
fn in_motion(keys: &[Keyframe], time: Option<f32>) -> bool {
    time.is_some() && !keys.is_empty()
}

/// その時刻に見えている姿勢。
fn pose_at(base: Transform, keys: &[Keyframe], time: Option<f32>) -> Transform {
    time.and_then(|t| kai_core::geom::sample(keys, t)).unwrap_or(base)
}

/// 見えている姿勢を直す。動きの途中なら、その時刻のキーに書く。
fn set_pose(base: &mut Transform, keys: &mut Vec<Keyframe>, time: Option<f32>, t: Transform) {
    if !in_motion(keys, time) {
        *base = t;
        return;
    }
    let time = time.expect("動きの時刻");
    let i = keys.partition_point(|k| k.time < time - 1.0e-4);
    match keys.get_mut(i).filter(|k| (k.time - time).abs() <= 1.0e-4) {
        Some(k) => k.transform = t,
        // 滑らかな区間の途中に足しても、そこで動きが角張らないようにする
        None => keys.insert(i, Keyframe { time, transform: t, ease: ease_at(keys, time) }),
    }
}

/// 「滑らか」を切り替えた後の進み方。止まると決めてあるキーは、止まるままにする。
fn turned(now: Ease, to: Ease) -> Ease {
    if to == Ease::Smooth && now == Ease::SmoothStop { now } else { to }
}

/// その時刻の進み方。
fn ease_at(keys: &[Keyframe], time: f32) -> Ease {
    keys.iter().rfind(|k| k.time <= time).map_or(Ease::Linear, |k| if k.ease == Ease::Linear { k.ease } else { Ease::Smooth })
}

fn pose_op(n: &Node, t: Transform, time: Option<f32>) -> WorldOp {
    if !in_motion(&n.keyframes, time) {
        return place_op(&n.id, t, None);
    }
    let (mut base, mut keys) = (n.transform, n.keyframes.clone());
    set_pose(&mut base, &mut keys, time, t);
    update(&n.id, |u| u.keyframes = Some(keys.iter().map(key_of).collect()))
}

fn place_op(id: &str, t: Transform, snap: Option<Snap>) -> WorldOp {
    WorldOp::Update {
        node_id: id.into(),
        name: None,
        location: Some(t.translation),
        rotation_deg: Some(t.euler_deg()),
        scale: Some(t.scale),
        snap,
        visible: None,
        parent: None,
        clear_parent: false,
        revision_id: None,
        materials: None,
        keyframes: None,
    }
}

fn key_of(k: &Keyframe) -> KeyArg {
    KeyArg {
        time: k.time,
        location: k.transform.translation,
        rotation_deg: Some(k.transform.euler_deg()),
        scale: Some(k.transform.scale),
        ease: k.ease,
    }
}

fn camera_op(id: Option<String>, name: &str, pose: Mat4, focal: f32, exposure_ev: Option<f32>) -> WorldOp {
    let (_, rotation, translation) = pose.to_scale_rotation_translation();
    let t = Transform { translation: translation.to_array(), rotation: rotation.to_array(), scale: [1.0; 3] };
    WorldOp::SetCamera {
        id,
        name: name.into(),
        location: t.translation,
        rotation_deg: Some(t.euler_deg()),
        look_at: None,
        focal_length_mm: focal,
        sensor_height_mm: 24.0,
        near_m: 0.1,
        exposure_ev,
        keyframes: vec![],
    }
}

/// 値を変えたカメラを、動きも含めてそのまま書き戻す。
fn keep_camera(c: &ShotCamera) -> WorldOp {
    WorldOp::SetCamera {
        id: Some(c.id.clone()),
        name: c.name.clone(),
        location: c.transform.translation,
        rotation_deg: Some(c.transform.euler_deg()),
        look_at: None,
        focal_length_mm: c.focal_length_mm,
        sensor_height_mm: c.sensor_height_mm,
        near_m: c.near_m,
        exposure_ev: c.exposure_ev,
        keyframes: c
            .keyframes
            .iter()
            .map(|k| CameraKey {
                time: k.time,
                location: k.transform.translation,
                rotation_deg: Some(k.transform.euler_deg()),
                look_at: None,
                ease: k.ease,
            })
            .collect(),
    }
}

fn valley() -> Terrain {
    Terrain {
        generator: kai_core::geom::terrain::GENERATOR,
        seed: 1,
        size_m: 1600.0,
        cells: 512,
        focus: 0.12,
        relief: Relief::Mountains { height_m: 260.0, feature_m: 420.0, valley_m: 40.0, rolling_m: 3.0 },
        surface: Surface { snow: 0.0, snow_line_m: 120.0, ..Default::default() },
    }
}

fn spread(at: Vec3, size: f32) -> Rules {
    Rules {
        seed: 1,
        center: [at.x, at.z],
        size: [120.0, 120.0],
        spacing_m: (size * 1.4).clamp(0.3, 40.0),
        max_count: 400,
        slope_deg: [0.0, 35.0],
        height_m: [-10_000.0, 10_000.0],
        road_distance_m: [3.0, 100_000.0],
        clump: 0.5,
        scale: [0.8, 1.2],
        align: 0.0,
        sink_m: 0.05,
        along_road: None,
    }
}

/// 人が置いたものを囲む箱。無ければ散布を含めた全体。
fn near_things(f: &Frame, s: &WorldState) -> Option<Bounds> {
    let mut placed = f.clone();
    let mine = |o: &String| s.nodes.iter().any(|n: &Node| n.id == *o);
    placed.batches.retain(|b| b.owners.iter().all(mine));
    placed.bounds().or_else(|| f.bounds())
}

/// 撮影用カメラの位置と向きを、観察用の視点に写す。
fn orbit_from(v: &View, distance: f32) -> Camera {
    let back = v.pose.z_axis.truncate();
    let distance = distance.clamp(2.0, 200.0);
    Camera {
        target: v.pose.w_axis.truncate() - back * distance,
        yaw: back.x.atan2(back.z),
        pitch: back.y.clamp(-1.0, 1.0).asin().clamp(-1.55, 1.55),
        distance,
        fov: v.yfov,
        ortho: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_a_pose_changes_only_the_moment_on_screen() {
        let at = |x: f32| Transform { translation: [x, 0.0, 0.0], ..Default::default() };
        let start = vec![
            Keyframe { time: 0.0, transform: at(0.0), ease: Ease::Linear },
            Keyframe { time: 4.0, transform: at(8.0), ease: Ease::Linear },
        ];
        let edit = |keys: &[Keyframe], time: f32, x| {
            let (mut base, mut keys) = (at(-1.0), keys.to_vec());
            set_pose(&mut base, &mut keys, Studio { time, ..Default::default() }.sample_time(), at(x));
            (base.translation[0], keys.iter().map(|k| (k.time, k.transform.translation[0])).collect::<Vec<_>>())
        };
        assert_eq!(edit(&[], 2.0, 5.0), (5.0, vec![]), "動きが無ければ、どの時刻でも元の姿勢");
        assert_eq!(edit(&start, 0.0, 5.0), (5.0, vec![(0.0, 0.0), (4.0, 8.0)]));
        assert_eq!(edit(&start, 2.0, 5.0), (-1.0, vec![(0.0, 0.0), (2.0, 5.0), (4.0, 8.0)]));
        assert_eq!(edit(&start, 4.0, 5.0), (-1.0, vec![(0.0, 0.0), (4.0, 5.0)]), "同じ時刻は置き換える");
        assert_eq!(edit(&start, 9.0, 5.0), (-1.0, vec![(0.0, 0.0), (4.0, 8.0), (9.0, 5.0)]));
        assert_eq!(pose_at(at(-1.0), &start, Some(2.0)).translation[0], 4.0);
        assert_eq!(pose_at(at(-1.0), &start, Studio::default().sample_time()).translation[0], -1.0);
    }

    #[test]
    fn inspecting_the_first_frame_uses_the_zero_key_and_leaves_the_base_intact() {
        let s = Studio { inspect_first_frame: true, ..Default::default() };
        assert_eq!(s.still("w", "c").time, Some(0.));
        assert_eq!(s.compared("w", "c").time, Some(0.));
        let mut base = Transform::default();
        let mut keys = vec![Keyframe { time: 0., transform: base, ease: Ease::Linear }];
        let next = Transform { translation: [0., -0.03, 0.], ..base };
        set_pose(&mut base, &mut keys, s.sample_time(), next);
        assert_eq!(base, Transform::default());
        assert_eq!(pose_at(base, &keys, s.sample_time()), next);
        assert_eq!(keys.len(), 1);
    }

    #[test]
    fn the_still_and_the_comparison_show_the_same_moment() {
        for time in [0.0, 1.5] {
            let s = Studio { time, ..Default::default() };
            let (a, b) = (s.still("w", "c"), s.compared("w", "c"));
            assert_eq!((a.time, a.camera_id), (b.time, b.camera_id));
            assert_eq!(a.time, (time > 0.0).then_some(time));
        }
    }
}
