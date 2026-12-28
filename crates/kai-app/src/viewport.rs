use crate::app::{ACCENT, App, Compare, MUTED, WARN};
use crate::world::Stage;
use eframe::egui::{self, Color32, Key, PointerButton, Sense, vec2};
use eframe::{egui_wgpu, wgpu};
use glam::{Mat4, Vec3};
use kai_core::geom::{Bounds, Transform, measure::model_bounds, pick};
use kai_core::service::{NodePatch, visible};
use kai_render::{Camera, Item, Renderer, Scene};
use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Select,
    Move,
}

pub struct Viewport {
    pub renderer: Renderer,
    texture: Option<egui::TextureId>,
    pub gpu: String,
    pub camera: Camera,
    pub wireframe: bool,
    pub grid: bool,
    pub mode: Mode,
    pub fit: bool,
    grab: Option<(String, Vec3, Transform)>,
    bounds: HashMap<(String, [u32; 16]), Option<Bounds>>,
    problems: Vec<String>,
    /// 描画の準備にかかった CPU 時間 (ms)。GPU の時間ではない
    pub cpu_ms: f32,
    pub rect: egui::Rect,
}

impl Viewport {
    pub fn new(rs: &egui_wgpu::RenderState) -> Self {
        let i = rs.adapter.get_info();
        Self {
            renderer: Renderer::new(rs.device.clone(), rs.queue.clone()),
            texture: None,
            gpu: format!("{} / {:?}", i.name, i.backend),
            camera: Camera::default(),
            wireframe: false,
            grid: true,
            mode: Mode::Select,
            fit: false,
            grab: None,
            bounds: HashMap::new(),
            problems: vec![],
            cpu_ms: 0.0,
            rect: egui::Rect::NOTHING,
        }
    }

    pub fn reset(&mut self) {
        self.camera = Camera::default();
        self.fit = true;
        self.grab = None;
        self.bounds.clear();
    }

    /// 掴んでいるモデルを、動かさずに手放す。
    pub fn release(&mut self) {
        self.grab = None;
    }

    pub fn stats(&self) -> kai_render::Stats {
        self.renderer.stats
    }

    fn cached_bounds(&mut self, key: &str, model: &kai_core::geom::Model, m: Mat4) -> Option<Bounds> {
        if self.bounds.len() > 4096 {
            self.bounds.clear();
        }
        *self.bounds.entry((key.to_owned(), m.to_cols_array().map(f32::to_bits))).or_insert_with(|| model_bounds(model, m))
    }

    fn look(&mut self, yaw: f32, pitch: f32) {
        self.camera.yaw = yaw.to_radians();
        self.camera.pitch = pitch.to_radians();
    }
}

struct Drawn {
    node: Option<String>,
    rev: String,
    world: Mat4,
    ghost: bool,
    bounds: Option<Bounds>,
}

impl App {
    pub fn viewport(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::from_rgb(42, 45, 49))).show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            let r = ui.allocate_rect(rect, Sense::click_and_drag());
            let start = Instant::now();
            self.draw_scene(ui, frame, &r);
            self.view.cpu_ms = self.view.cpu_ms * 0.9 + start.elapsed().as_secs_f32() * 100.0;
            self.toolbar(ui, rect);
            self.overlay(ui, rect);
        });
    }

    fn draw_scene(&mut self, ui: &egui::Ui, frame: &mut eframe::Frame, r: &egui::Response) {
        let rect = r.rect;
        self.view.rect = rect;
        let ppp = ui.ctx().pixels_per_point();
        let size = [(rect.width() * ppp).round().max(1.0) as u32, (rect.height() * ppp).round().max(1.0) as u32];
        let aspect = size[0] as f32 / size[1] as f32;
        self.navigate(ui, r);
        if self.stage != Stage::Modeling {
            if !self.make_target(frame, size) {
                return;
            }
            self.draw_world(ui, r, size);
            if let (Some(t), true) = (self.view.texture, self.studio.loaded.is_some()) {
                ui.painter().image(t, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            }
            self.world_marks(ui, rect);
            return;
        }

        // 描くものを集める
        let mut drawn: Vec<Drawn> = Vec::new();
        if let Some(o) = &self.open {
            let nodes = o.live_nodes();
            for n in &nodes {
                let Some(a) = n.asset.as_ref().and_then(|id| o.asset(id)) else { continue };
                if !visible(&nodes, n) {
                    continue;
                }
                let world = o.world(&nodes, &n.id);
                let compare = o.compare.as_ref().filter(|_| o.selected.as_ref() == Some(&n.id));
                let rev = compare.map_or(&a.current, |c| &c.0).clone();
                if let Some((_, b, how)) = compare {
                    let width = |id: &str| o.model(id).and_then(|m| model_bounds(m, world)).map_or(1.0, |b| b.size()[0]);
                    let shift = if *how == Compare::SideBySide { (width(&rev) + width(b)) * 0.5 * 1.15 } else { 0.0 };
                    drawn.push(Drawn {
                        node: None,
                        rev: b.clone(),
                        world: Mat4::from_translation(Vec3::X * shift) * world,
                        ghost: *how == Compare::Overlay,
                        bounds: None,
                    });
                }
                drawn.push(Drawn { node: Some(n.id.clone()), rev, world, ghost: false, bounds: None });
            }
        }
        let mut all: Option<Bounds> = None;
        if let Some(o) = &self.open {
            for d in &mut drawn {
                if let Some(m) = o.model(&d.rev) {
                    d.bounds = self.view.cached_bounds(&d.rev, m, d.world);
                    if let Some(b) = d.bounds {
                        all = Some(Bounds::union(all, b));
                    }
                }
            }
        }
        if self.view.fit
            && let Some(b) = all
        {
            self.view.camera.fit(&b, aspect);
            // 形状の読み込みがすべて終わるまでは合わせ続ける
            self.view.fit = drawn.iter().any(|d| d.bounds.is_none() && self.open.as_ref().is_some_and(|o| !o.models.contains_key(&d.rev)));
        }
        self.pick_and_move(ui, r, &drawn, aspect);

        if !self.make_target(frame, size) {
            return;
        }
        let mut items = Vec::new();
        if let Some(o) = &self.open {
            for d in &drawn {
                let Some(m) = o.model(&d.rev) else { continue };
                let node = d.node.as_ref().and_then(|id| o.snap.state.nodes.iter().find(|n| n.id == *id));
                let draft = o.draft_material.as_ref().filter(|(id, _)| d.node.as_ref() == Some(id)).map(|(_, m)| m);
                items.push(Item {
                    key: &d.rev,
                    model: m,
                    world: d.world,
                    material: draft.or(node.and_then(|n| n.material.as_ref())),
                    selected: d.node.is_some() && d.node == o.selected && o.compare.is_none(),
                    ghost: d.ghost,
                    bounds: d.bounds,
                });
            }
        }
        let v = &mut self.view;
        v.problems = v.renderer.render(&Scene { items, camera: v.camera, wireframe: v.wireframe, grid: v.grid });
        if let Some(t) = v.texture {
            ui.painter().image(t, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        if let Some((a, b, Compare::SideBySide)) = self.open.as_ref().and_then(|o| o.compare.as_ref()) {
            for d in drawn.iter().filter(|d| d.rev == *a || d.rev == *b) {
                let Some(b) = d.bounds else { continue };
                let top = b.center() + Vec3::Y * b.size()[1] * 0.5;
                if let (Some(p), Some(rev)) = (self.view.camera.project(top, aspect), self.open.as_ref().and_then(|o| o.revision(&d.rev))) {
                    let at =
                        egui::pos2(rect.left() + (p[0] * 0.5 + 0.5) * rect.width(), rect.top() + (0.5 - p[1] * 0.5) * rect.height() - 10.0);
                    label(ui, at, &format!("r{} {}", rev.number, rev.note));
                }
            }
        }
    }

    /// 描く先の大きさを合わせる。GPU が無ければ false。
    fn make_target(&mut self, frame: &eframe::Frame, size: [u32; 2]) -> bool {
        let Some(rs) = frame.wgpu_render_state() else { return false };
        if self.view.renderer.resize(size) || self.view.texture.is_none() {
            let view = self.view.renderer.output().expect("resized");
            let mut er = rs.renderer.write();
            match self.view.texture {
                Some(id) => er.update_egui_texture_from_wgpu_texture(&rs.device, &view, wgpu::FilterMode::Linear, id),
                None => self.view.texture = Some(er.register_native_texture(&rs.device, &view, wgpu::FilterMode::Linear)),
            }
        }
        true
    }

    fn navigate(&mut self, ui: &egui::Ui, r: &egui::Response) {
        let h = r.rect.height().max(1.0);
        let shift = ui.input(|i| i.modifiers.shift);
        let d = r.drag_delta();
        let cam = &mut self.view.camera;
        let grabbing = self.view.grab.is_some()
            || self.studio.grab.is_some()
            || (self.view.mode == Mode::Move && r.drag_started_by(PointerButton::Primary));
        if r.dragged_by(PointerButton::Middle)
            || (r.dragged_by(PointerButton::Secondary))
            || (r.dragged_by(PointerButton::Primary) && shift && !grabbing)
        {
            cam.pan(d.x / h, d.y / h);
        } else if r.dragged_by(PointerButton::Primary) && !grabbing {
            cam.orbit(d.x, d.y);
        }
        if r.hovered() {
            let s = ui.input(|i| i.smooth_scroll_delta().y);
            if s != 0.0 {
                cam.zoom(s * 0.0025);
            }
        }
        if !ui.ctx().egui_wants_keyboard_input() {
            let hit = |k| ui.input(|i| i.key_pressed(k) && i.modifiers.is_none());
            if hit(Key::F) {
                self.view.fit = true;
            }
            if hit(Key::W) {
                self.view.wireframe ^= true;
            }
            if hit(Key::G) {
                self.view.mode = if self.view.mode == Mode::Move { Mode::Select } else { Mode::Move };
            }
            for (k, y, p) in [(Key::Num1, 0.0, 0.0), (Key::Num3, 90.0, 0.0), (Key::Num7, 0.0, 89.0)] {
                if hit(k) {
                    self.view.look(y, p);
                }
            }
        }
    }

    fn pick_and_move(&mut self, ui: &egui::Ui, r: &egui::Response, drawn: &[Drawn], aspect: f32) {
        let ray = |p: egui::Pos2, cam: &Camera| {
            cam.ray([(p.x - r.rect.left()) / r.rect.width() * 2.0 - 1.0, 1.0 - (p.y - r.rect.top()) / r.rect.height() * 2.0], aspect)
        };
        let find = |o: &crate::app::Open, p: egui::Pos2, cam: &Camera| {
            let (from, dir) = ray(p, cam);
            drawn
                .iter()
                .filter_map(|d| Some((d.node.clone()?, pick::raycast(o.model(&d.rev)?, d.world, from, dir)?)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(id, t)| (id, from + dir * t))
        };
        let cam = self.view.camera;
        let Some(o) = &mut self.open else { return };
        if r.clicked()
            && let Some(p) = r.interact_pointer_pos()
        {
            let hit = find(o, p, &cam).map(|h| h.0);
            if hit != o.selected {
                o.compare = None;
                o.selected = hit;
            }
        }
        if self.view.mode != Mode::Move {
            return;
        }
        if r.drag_started_by(PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
            && let Some((id, at)) = find(o, p, &cam)
        {
            let t = o.snap.state.nodes.iter().find(|n| n.id == id).map(|n| n.transform).unwrap_or_default();
            o.selected = Some(id.clone());
            self.view.grab = Some((id, at, t));
        }
        let Some((id, at, before)) = self.view.grab.clone() else { return };
        if let Some(p) = r.interact_pointer_pos() {
            // 掴んだ高さの水平面に沿って動かす。Shift なら上下
            let up = ui.input(|i| i.modifiers.shift);
            let normal = if up { Vec3::new(cam.yaw.sin(), 0.0, cam.yaw.cos()) } else { Vec3::Y };
            let (from, dir) = ray(p, &cam);
            let k = dir.dot(normal);
            if k.abs() > 0.02 {
                let hit = from + dir * ((at - from).dot(normal) / k);
                let mut delta = hit - at;
                if up {
                    delta = Vec3::Y * delta.y;
                }
                let parent = o.snap.state.nodes.iter().find(|n| n.id == id).and_then(|n| n.parent.clone());
                let pw = parent.map_or(Mat4::IDENTITY, |p| o.world(&o.snap.state.nodes, &p));
                let mut t = before;
                let moved = Vec3::from(t.translation) + pw.inverse().transform_vector3(delta);
                if moved.is_finite() && delta.length() < cam.distance * 50.0 {
                    t.translation = moved.to_array();
                    o.draft = Some((id.clone(), t));
                }
            }
        }
        if r.drag_stopped() {
            self.view.grab = None;
            if let Some((id, t)) = o.draft.take()
                && t != before
            {
                self.patch("移動", &id, NodePatch { transform: Some(t), ..Default::default() });
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let area = egui::Rect::from_min_size(rect.min + vec2(12.0, 12.0), vec2(rect.width() - 24.0, 32.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.horizontal(|ui| {
                let v = &mut self.view;
                ui.selectable_value(&mut v.mode, Mode::Select, "選択").on_hover_text("クリックで選択、ドラッグで回転");
                ui.selectable_value(&mut v.mode, Mode::Move, "移動").on_hover_text("モデルをドラッグして水平に動かす。Shift で上下 (G)");
                ui.separator();
                if self.stage != Stage::Modeling {
                    use kai_core::world::Quality;
                    for (q, name) in [(Quality::Draft, "下書き"), (Quality::Standard, "標準"), (Quality::High, "高品質")] {
                        ui.selectable_value(&mut self.studio.quality, q, name)
                            .on_hover_text("影の細かさと、物の隙間の暗がり (AO) だけが変わる");
                    }
                    ui.separator();
                    if ui.button("寄せる").on_hover_text("選んだもの、無ければ置いたもの全体を画面に収める (F)").clicked()
                    {
                        v.fit = true;
                    }
                    if self.studio.busy {
                        ui.spinner();
                    }
                    return;
                }
                ui.selectable_value(&mut v.wireframe, false, "ソリッド");
                ui.selectable_value(&mut v.wireframe, true, "ワイヤー").on_hover_text("W");
                ui.separator();
                ui.selectable_value(&mut v.camera.ortho, false, "透視");
                ui.selectable_value(&mut v.camera.ortho, true, "正投影");
                ui.separator();
                for (name, y, p) in [("正面", 0.0, 0.0), ("右", 90.0, 0.0), ("上", 0.0, 89.0)] {
                    if ui.button(name).clicked() {
                        v.look(y, p);
                    }
                }
                if ui.button("全体").on_hover_text("すべてのモデルを画面に収める (F)").clicked() {
                    v.fit = true;
                }
                ui.checkbox(&mut v.grid, "グリッド");
            });
        });
    }

    fn overlay(&self, ui: &egui::Ui, rect: egui::Rect) {
        let mut lines = vec![(format!("表示: 界エンジン — {}", self.view.gpu), MUTED)];
        if self.stage != Stage::Modeling {
            let s = self.view.stats();
            lines.push((format!("置いた数 {} / 視野の中 {}", s.instances, s.visible), MUTED));
            if self
                .studio
                .loaded
                .as_ref()
                .is_some_and(|l| l.state.environment.hdri.as_ref().is_some_and(|h| h.mode == kai_core::world::HdriMode::Backdrop))
            {
                lines.push(("HDRI は背景だけで、照明には使っていません".into(), WARN));
            }
            lines.extend(self.studio.problems.iter().map(|p| (p.clone(), WARN)));
        } else if let Some(o) = &self.open {
            if let Some(r) = o.node().and_then(|n| o.current(n)) {
                lines.push((format!("生成: {} {}", crate::panels::engine_name(&r.provenance.engine), r.provenance.engine_version), ACCENT));
            }
            let loading = o.snap.state.assets.iter().filter(|a| !o.models.contains_key(&a.current)).count();
            if loading > 0 {
                lines.push((format!("読み込み中: {loading}"), WARN));
            }
        }
        lines.extend(self.view.problems.iter().map(|p| (p.clone(), WARN)));
        let font = egui::FontId::proportional(12.0);
        for (i, (t, c)) in lines.iter().rev().enumerate() {
            let at = rect.left_bottom() + vec2(14.0, -12.0 - 18.0 * i as f32);
            let text = ui.painter().layout_no_wrap(t.clone(), font.clone(), *c);
            let place = egui::Rect::from_min_size(at - vec2(0.0, text.size().y), text.size());
            // 雪や空の上でも読めるように、下地を敷く
            if self.stage != Stage::Modeling {
                ui.painter().rect_filled(place.expand2(vec2(5.0, 1.0)), 2.0, Color32::from_black_alpha(130));
            }
            ui.painter().galley(place.min, text, *c);
        }
    }
}

fn label(ui: &egui::Ui, at: egui::Pos2, text: &str) {
    let g = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(13.0), Color32::WHITE);
    let r = egui::Rect::from_center_size(at, g.size()).expand2(vec2(8.0, 4.0));
    ui.painter().rect_filled(r, 4.0, Color32::from_rgba_unmultiplied(20, 22, 25, 220));
    ui.painter().galley(r.min + vec2(8.0, 4.0), g, Color32::WHITE);
}
