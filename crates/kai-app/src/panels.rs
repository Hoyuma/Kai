use crate::app::{ACCENT, App, BAD, Compare, GOOD, MUTED, WARN, origin_name};
use crate::commands::{Cmd, entry};
use crate::settings::Page;
use crate::world::Stage;
use eframe::egui::{self, Color32, DragValue, RichText};
use kai_core::blender::{Bevel, PartSpec, Shape, outline};
use kai_core::geom::{CheckStatus, Keyframe, Material, Primitive, Transform, sample};
use kai_core::job::{Job, JobStatus};
use kai_core::model::{FileRole, Recipe, Revision};
use kai_core::service::{About, GenerateParams, JobOptions, NodePatch, RenderParams, ReviewParams};
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    History,
    Measure,
    Jobs,
    Motion,
}

pub struct PartForm {
    solid: bool,
    name: String,
    shape: Shape,
    size: [f32; 3],
    bevel: f32,
    material: Material,
}

impl Default for PartForm {
    fn default() -> Self {
        Self { solid: false, name: "部品".into(), shape: Shape::Box, size: [1.0; 3], bevel: 0.05, material: Material::default() }
    }
}

/// 画面の中央に出す、小さな窓。
pub fn window(title: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_owned()).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0])
}

/// 失敗した処理の、次の行動。
fn next_step(code: &str) -> &'static str {
    match code {
        "engine_unavailable" => "設定の「エンジン」で、エンジンが見つかっているか確かめてください",
        "timeout" => "部品や画像の大きさを減らすか、もう一度やり直してください",
        "busy" => "ほかの処理が終わってから、やり直してください",
        "interrupted" | "cancelled" => "同じ内容で、もう一度始められます",
        "invalid_argument" | "unsupported" | "limit_exceeded" => "同じ内容ではまた失敗します。内容を直して、もう一度頼んでください",
        "not_found" | "corrupt" => "使っているモデルやファイルが残っているか確かめてください",
        _ => "一度やり直し、同じ所で失敗するなら内容を変えてください",
    }
}

pub fn engine_name(e: &str) -> &str {
    match e {
        "kai" => "界",
        "blender" => "Blender",
        "import" => "取り込み",
        "solidcraft" => "SolidCraft",
        o => o,
    }
}

pub fn job_name(j: &Job) -> &'static str {
    match j.kind.as_str() {
        "generate" if j.engine == "solidcraft" => "SolidCraft 生成",
        "generate" => "Blender 生成",
        "render" => "Blender レンダリング",
        "import" => "Blender ファイルの変換",
        "review" => "スマホ用の書き出し",
        "aero" => "空力の比較",
        "world_render" if j.params["lens"].is_object() => "Cycles で撮影",
        "world_render" => "Cycles との比較",
        "movie" => "動画の書き出し",
        kai_core::asks::KIND => "スマホからの依頼",
        _ => "処理",
    }
}

pub fn status(s: CheckStatus) -> (&'static str, Color32) {
    match s {
        CheckStatus::Pass => ("検証 合格", GOOD),
        CheckStatus::Fail => ("検証 不合格", BAD),
        CheckStatus::Unverified => ("一部未検証", WARN),
    }
}

/// この版を含む、完了した書き出しか。
fn can_share(j: &kai_core::job::Job, revision: &str) -> bool {
    let ids = j.params["revision_ids"].as_array();
    j.kind == "review"
        && j.status == kai_core::job::JobStatus::Succeeded
        && ids.is_some_and(|v| v.iter().any(|x| x == revision))
        && j.result.as_ref().is_some_and(|r| r["sha256"].is_string())
}

/// 欄の見出し。
pub fn section(ui: &mut egui::Ui, t: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(t).color(Color32::from_rgb(236, 239, 242)).size(14.0).strong());
    ui.add_space(1.0);
}

/// 3 つの数値。(値が変わった, 編集を終えた) を返す。
pub fn xyz(ui: &mut egui::Ui, name: &str, v: &mut [f32], speed: f64, suffix: &str) -> (bool, bool) {
    let (mut changed, mut done) = (false, false);
    ui.horizontal(|ui| {
        ui.set_height(24.0);
        ui.add_sized([34.0, 24.0], egui::Label::new(name));
        for x in v {
            let r = ui.add_sized([68.0, 24.0], DragValue::new(x).speed(speed).max_decimals(4).suffix(suffix));
            changed |= r.changed();
            // 支援技術からの入力は、ドラッグもフォーカスも伴わずに値だけが変わる
            done |= r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged() && !r.has_focus());
        }
    });
    (changed, done)
}

pub fn material_ui(ui: &mut egui::Ui, m: &mut Material) -> (bool, bool) {
    let (mut changed, mut done) = (false, false);
    ui.horizontal(|ui| {
        ui.label("色");
        // egui の Rgba は線形なので、そのまま材質の値になる
        let mut c = [m.base_color[0], m.base_color[1], m.base_color[2]];
        let r = ui.color_edit_button_rgb(&mut c);
        if r.changed() {
            m.base_color[..3].copy_from_slice(&c);
            changed = true;
        }
    });
    for (name, v) in [("金属", &mut m.metallic), ("粗さ", &mut m.roughness)] {
        let r = ui.add(egui::Slider::new(v, 0.0..=1.0).text(name));
        changed |= r.changed();
        done |= r.drag_stopped() || r.lost_focus();
    }
    (changed, done)
}

impl App {
    pub fn panels(&mut self, ui: &mut egui::Ui) {
        if self.bottom {
            egui::Panel::bottom("bottom").resizable(true).default_size(190.0).size_range(110.0..=420.0).show(ui, |ui| self.bottom(ui));
        } else {
            egui::Panel::bottom("bottom line").exact_size(34.0).show(ui, |ui| self.bottom_bar(ui));
        }
        // 小さい窓では、3D ビューの場所を残す
        let room = ui.available_width();
        let (left, right) = ((room * 0.2).clamp(200.0, 262.0), (room * 0.24).clamp(280.0, 316.0));
        egui::Panel::left("left").resizable(true).default_size(left).size_range(190.0..=420.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match self.stage {
                Stage::Modeling => self.left(ui),
                Stage::World => self.world_left(ui),
                Stage::Cinema => self.cinema_left(ui),
            });
        });
        egui::Panel::right("right").resizable(true).default_size(right).size_range(270.0..=460.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match self.stage {
                Stage::Modeling => self.inspector(ui),
                _ => self.world_inspector(ui),
            });
        });
    }

    /// 上の 2 段。1 段目はどこにいるか、2 段目は何をしているか。
    pub fn top(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let working = self.open.is_some() && !self.home;
        egui::Panel::top("menu").exact_size(32.0).show(ui, |ui| {
            let roomy = |s: &mut egui::Style| {
                egui::containers::menu::menu_style(s);
                s.spacing.button_padding = egui::vec2(8.0, 4.0);
            };
            ui.add_space(3.0);
            egui::MenuBar::new().style(roomy).ui(ui, |ui| {
                if ui
                    .add(egui::Button::selectable(self.home && self.page.is_none(), "ホーム"))
                    .on_hover_text("作品の一覧に戻る (Ctrl+H)")
                    .clicked()
                {
                    self.go_home(&ctx);
                }
                self.menus(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::selectable(self.page.is_some(), "設定")).on_hover_text("Ctrl+,").clicked() {
                        self.page = if self.page.is_some() { None } else { Some(crate::settings::Page::General) };
                    }
                    if ui.button("操作を探す").on_hover_text("名前で探して、すぐ実行する (Ctrl+K)").clicked() {
                        self.run(&ctx, Cmd::Palette);
                    }
                    if let Some(o) = self.open.as_ref().filter(|_| working) {
                        ui.separator();
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(&o.snap.project.name).strong()).truncate());
                            ui.label(RichText::new("保存済み").color(MUTED).size(11.5)).on_hover_text("変えるたびに自動で保存されます");
                        });
                    }
                });
            });
        });
        if !working || self.page.is_some() {
            return;
        }
        egui::Panel::top("tools").exact_size(44.0).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                for (s, c, name, tip) in [
                    (Stage::Modeling, Cmd::Modeling, "造形", "モデルを作り、測り、版を比べる (Ctrl+1)"),
                    (Stage::World, Cmd::World, "世界", "モデルを地形に並べ、空と光を決める (Ctrl+2)"),
                    (Stage::Cinema, Cmd::Cinema, "撮影", "カメラを置いて撮る (Ctrl+3)"),
                ] {
                    let b = egui::Button::selectable(self.stage == s, RichText::new(name).size(15.0)).min_size(egui::vec2(66.0, 30.0));
                    if ui.add(b.frame_when_inactive(true)).on_hover_text(tip).clicked() {
                        self.run(&ctx, c);
                    }
                }
                ui.separator();
                for c in [Cmd::Undo, Cmd::Redo] {
                    let (e, why) = (entry(c), self.blocked(c));
                    let r = ui.add_enabled(why.is_none(), egui::Button::new(e.name));
                    if r.on_hover_text(e.key_text()).on_disabled_hover_text(why.unwrap_or("")).clicked() {
                        self.run(&ctx, c);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("スマホへ送る").on_hover_text("選んだモデルを送る。預けたものと、登録したスマホも見られる").clicked()
                    {
                        self.run(&ctx, Cmd::Phone);
                    }
                });
            });
        });
    }

    /// 処理の一覧を広げて見せる。
    pub fn show_jobs(&mut self) {
        self.tab = Tab::Jobs;
        self.bottom = true;
    }

    pub fn add_primitive(&mut self, p: Primitive) {
        self.stage = Stage::Modeling;
        let t = Transform { translation: [0.0, p.nominal_size()[1] / 2.0, 0.0], ..Default::default() };
        let made = self.act(&format!("{}を追加", p.label()), |k, s, e| {
            k.create_primitive(s, e, p.label(), Recipe { primitive: p, material: Material::default() }, t, About::note("基本形状を作成"))
        });
        if let (Some(c), Some(o)) = (made, &mut self.open) {
            o.selected = c.node_id;
            self.view.fit = o.snap.state.nodes.len() == 1;
        }
    }

    fn left(&mut self, ui: &mut egui::Ui) {
        section(ui, "モデル");
        let Some(o) = &self.open else { return };
        let nodes = o.snap.state.nodes.clone();
        if nodes.is_empty() {
            ui.label(RichText::new("まだ何もありません。下の「形を足す」から始めるか、.glb / .blend を窓に落としてください。AI にも頼めます (ヘルプ → AI とつなぐ)。").color(MUTED));
        }
        let mut click = None;
        let mut toggle = None;
        let mut menu = None;
        let mut stack: Vec<(usize, usize)> =
            nodes.iter().enumerate().rev().filter(|(_, n)| n.parent.is_none()).map(|(i, _)| (i, 0)).collect();
        while let Some((i, depth)) = stack.pop() {
            let n = &nodes[i];
            ui.horizontal(|ui| {
                ui.add_space(depth as f32 * 14.0);
                let mut v = n.visible;
                if ui.checkbox(&mut v, "").on_hover_text("表示").changed() {
                    toggle = Some((n.id.clone(), v));
                }
                let r = ui.selectable_label(o.selected.as_ref() == Some(&n.id), &n.name);
                if r.clicked() || r.secondary_clicked() {
                    click = Some(n.id.clone());
                }
                let id = r.id.with((&o.snap.project.id, o.snap.project.generation, &n.id));
                egui::Popup::context_menu(&r).id(id).show(|ui| {
                    for c in [Cmd::Measure, Cmd::Fit, Cmd::History, Cmd::Final, Cmd::Phone, Cmd::Remove] {
                        if ui.button(entry(c).name).clicked() {
                            menu = Some(c);
                            ui.close();
                        }
                    }
                });
                if let Some(r) = o.current(n) {
                    ui.label(RichText::new(format!("{} r{}", engine_name(&r.provenance.engine), r.number)).color(MUTED).size(11.5));
                }
            });
            stack.extend(nodes.iter().enumerate().rev().filter(|(_, c)| c.parent.as_ref() == Some(&n.id)).map(|(j, _)| (j, depth + 1)));
        }
        if let (Some(id), Some(o)) = (click, &mut self.open) {
            if o.selected.as_ref() != Some(&id) {
                o.compare = None;
            }
            o.selected = Some(id);
        }
        if let Some(c) = menu {
            self.run(&ui.ctx().clone(), c);
        }
        if let Some((id, v)) = toggle {
            self.patch(if v { "表示" } else { "非表示" }, &id, NodePatch { visible: Some(v), ..Default::default() });
        }

        section(ui, "形を足す");
        ui.horizontal_wrapped(|ui| {
            for (c, name) in [(Cmd::AddBox, "箱"), (Cmd::AddSphere, "球"), (Cmd::AddCylinder, "円柱"), (Cmd::AddPlane, "平面")] {
                if ui.button(name).clicked() {
                    self.run(&ui.ctx().clone(), c);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("部品を作る…").on_hover_text("Blender か SolidCraft で、角の丸い部品や厳密な寸法の部品を作る").clicked()
            {
                self.run(&ui.ctx().clone(), Cmd::Part);
            }
            if ui.button("取り込む…").on_hover_text(".glb / .blend を複製して取り込む (Ctrl+I)").clicked() {
                self.run(&ui.ctx().clone(), Cmd::Import);
            }
        });
        self.revisions(ui);
    }

    fn revisions(&mut self, ui: &mut egui::Ui) {
        let Some(o) = &self.open else { return };
        let Some(asset) = o.node().and_then(|n| o.asset(n.asset.as_ref()?)) else { return };
        section(ui, "版");
        ui.label(RichText::new("直すたびに増えます。元の版は消えません。").color(MUTED).size(11.5));
        let revs: Vec<Revision> = o.revisions.get(&asset.id).cloned().unwrap_or_default();
        let (asset_id, current) = (asset.id.clone(), asset.current.clone());
        let (mut use_rev, mut compare) = (None, None);
        for r in revs.iter().rev() {
            let here = r.id == current;
            egui::Frame::NONE
                .fill(if here { Color32::from_rgb(38, 58, 66) } else { Color32::from_rgb(38, 42, 47) })
                .corner_radius(4.0)
                .inner_margin(7.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.strong(format!("r{}", r.number));
                        ui.label(engine_name(&r.provenance.engine));
                        let (t, c) = status(r.status);
                        ui.label(RichText::new(t).color(c).size(11.5));
                    });
                    if !r.note.is_empty() {
                        ui.label(&r.note);
                    }
                    let s = r.measurement.size;
                    ui.label(
                        RichText::new(format!("{:.3} × {:.3} × {:.3} m　{}", s[0], s[1], s[2], kai_core::time::local(&r.created_at)))
                            .color(MUTED)
                            .size(11.5),
                    );
                    ui.horizontal(|ui| {
                        if here {
                            ui.label(RichText::new("表示中").color(ACCENT).size(12.0));
                        } else {
                            if ui.small_button("この版を使う").clicked() {
                                use_rev = Some(r.id.clone());
                            }
                            if ui.small_button("比べる").clicked() {
                                compare = Some(r.id.clone());
                            }
                        }
                    });
                });
        }
        if let Some(id) = use_rev {
            self.act("版を切り替え", |k, s, e| k.set_current(s, e, &asset_id, &id));
            if let Some(o) = &mut self.open {
                o.compare = None;
                o.draft_recipe = None;
            }
        }
        if let (Some(b), Some(o)) = (compare, &mut self.open) {
            *o.watch.extra.lock().unwrap() = vec![b.clone()];
            o.compare = Some((current, b, Compare::SideBySide));
            self.view.fit = true;
        }
    }

    fn inspector(&mut self, ui: &mut egui::Ui) {
        let Some(o) = &self.open else { return };
        let Some(node) = o.node().cloned() else {
            section(ui, "選んだもの");
            ui.label(RichText::new("左の一覧か 3D ビューでモデルを選ぶと、寸法・材質・検証・スマホへの送信がここに出ます。").color(MUTED));
            section(ui, "3D ビューの操作");
            egui::Grid::new("mouse").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                for (a, b) in crate::settings::MOUSE.iter().take(5) {
                    ui.label(RichText::new(*a).color(MUTED));
                    ui.label(*b);
                    ui.end_row();
                }
            });
            if ui.button("ショートカットを全部見る").clicked() {
                self.run(&ui.ctx().clone(), Cmd::Keys);
            }
            return;
        };
        let rev = o.current(&node).cloned();
        let comparing = o.compare.is_some();
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&node.name).size(18.0).strong());
            if let Some(r) = &rev {
                ui.label(RichText::new(format!("{} r{}", engine_name(&r.provenance.engine), r.number)).color(MUTED));
                let (t, c) = status(r.status);
                ui.label(RichText::new(t).color(c).size(12.0));
            }
        });
        if comparing {
            self.compare_ui(ui);
        }
        if let Some(r) = &rev {
            egui::Frame::NONE.fill(Color32::from_rgb(38, 43, 49)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("決定してスマホへ").size(14.0).strong());
                self.final_ui(ui, r);
            });
        }
        self.name_and_place(ui, &node);
        if let Some(r) = &rev {
            if let Some(recipe) = &r.recipe {
                self.recipe_ui(ui, node.asset.as_deref().unwrap_or(""), &r.id, recipe);
            }
            if !comparing {
                self.surface_ui(ui, r);
            }
            self.material_override(ui, &node, r);
            self.facts(ui, r);
            self.reviews(ui, r);
        }
        ui.add_space(12.0);
        if ui
            .button(RichText::new("シーンから外す").color(BAD))
            .on_hover_text("モデルと版は残ります。「元に戻す」で戻せます (Delete)")
            .clicked()
        {
            self.run(&ui.ctx().clone(), Cmd::Remove);
        }
        ui.add_space(12.0);
    }

    fn name_and_place(&mut self, ui: &mut egui::Ui, node: &kai_core::model::Node) {
        let Some(o) = &mut self.open else { return };
        let mut patch = None;
        let live = o.discard == 0;
        section(ui, "名前");
        let mut name = o.draft_name.as_ref().filter(|(id, _)| *id == node.id).map_or(node.name.clone(), |d| d.1.clone());
        let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY));
        if live && r.changed() {
            o.draft_name = Some((node.id.clone(), name.clone()));
        }
        if r.lost_focus() {
            o.draft_name = None;
            if live && name != node.name {
                patch = Some(("名前を変更", NodePatch { name: Some(name), ..Default::default() }));
            }
        }
        section(ui, "位置 (m)・回転 (度)・拡大");
        let mut t = o.draft.as_ref().filter(|(id, _)| *id == node.id).map_or(node.transform, |d| d.1);
        let mut e = t.euler_deg();
        let a = xyz(ui, "位置", &mut t.translation, 0.01, "");
        let b = xyz(ui, "回転", &mut e, 0.5, "");
        let c = xyz(ui, "拡大", &mut t.scale, 0.01, "");
        if b.0 {
            t.set_euler_deg(e);
        }
        if live && (a.0 || b.0 || c.0) {
            o.draft = Some((node.id.clone(), t));
        }
        if a.1 || b.1 || c.1 {
            o.draft = None;
            if live && t != node.transform {
                patch = Some(("位置・回転・拡大を変更", NodePatch { transform: Some(t), ..Default::default() }));
            }
        }
        if !node.keyframes.is_empty() {
            ui.label(RichText::new("動きが付いています。停止中 (0 秒) はここの値、再生中はキーの値で表示します。").color(MUTED).size(11.5));
        }
        if let Some((l, p)) = patch {
            self.patch(l, &node.id, p);
        }
    }

    fn recipe_ui(&mut self, ui: &mut egui::Ui, asset: &str, rev: &str, recipe: &Recipe) {
        let Some(o) = &mut self.open else { return };
        section(ui, "形の寸法 (m)");
        let mut d = o.draft_recipe.as_ref().filter(|(id, _)| id == rev).map_or(recipe.clone(), |d| d.1.clone());
        let num = |ui: &mut egui::Ui, name: &str, v: &mut f32| {
            ui.horizontal(|ui| {
                ui.label(name);
                ui.add(DragValue::new(v).speed(0.01).range(0.001..=10_000.0).max_decimals(4).suffix(" m"));
            });
        };
        match &mut d.primitive {
            Primitive::Box { size } => {
                xyz(ui, "XYZ", size, 0.01, "");
            }
            Primitive::Sphere { radius, .. } => num(ui, "半径", radius),
            Primitive::Cylinder { radius, height, .. } => {
                num(ui, "半径", radius);
                num(ui, "高さ", height);
            }
            Primitive::Plane { size } => {
                num(ui, "X", &mut size[0]);
                num(ui, "Z", &mut size[1]);
            }
            Primitive::Conifer { height, seed, snow } => {
                num(ui, "高さ", height);
                ui.add(DragValue::new(seed).prefix("seed "));
                ui.add(egui::Slider::new(snow, 0.0..=1.0).text("雪"));
            }
            Primitive::Rock { size, seed, snow } => {
                xyz(ui, "大きさ", size, 0.01, "");
                ui.add(DragValue::new(seed).prefix("seed "));
                ui.add(egui::Slider::new(snow, 0.0..=1.0).text("雪"));
            }
        }
        let changed = d != *recipe;
        o.draft_recipe = changed.then(|| (rev.to_string(), d.clone()));
        if ui.add_enabled(changed, egui::Button::new("この寸法で新しい版を作る")).clicked() {
            self.act("寸法を変更", |k, s, e| k.revise_primitive(s, e, asset, d, About::note("寸法を変更")));
            if let Some(o) = &mut self.open {
                o.draft_recipe = None;
            }
        }
    }

    fn material_override(&mut self, ui: &mut egui::Ui, node: &kai_core::model::Node, rev: &Revision) {
        let Some(o) = &mut self.open else { return };
        section(ui, "材質 (この場所だけの差し替え)");
        let mut patch = None;
        match &node.material {
            None => {
                let names: Vec<&str> = rev.measurement.materials.iter().map(|m| m.name.as_str()).collect();
                ui.label(format!("モデルの材質: {}", names.join("、")));
                if ui.button("差し替える").clicked() {
                    patch = Some(Some(rev.measurement.materials.first().cloned().unwrap_or_default()));
                }
            }
            Some(m) => {
                let mut d = o.draft_material.as_ref().filter(|(id, _)| *id == node.id).map_or(m.clone(), |d| d.1.clone());
                let (changed, done) = material_ui(ui, &mut d);
                if changed && o.discard == 0 {
                    o.draft_material = Some((node.id.clone(), d.clone()));
                }
                // 色の選択は別の窓なので、窓が閉じてマウスを離したら確定する
                let settled = o.draft_material.is_some() && !changed && !ui.input(|i| i.pointer.any_down());
                if done || settled {
                    o.draft_material = None;
                    if d != *m && o.discard == 0 {
                        patch = Some(Some(d));
                    }
                }
                if ui.button("モデルの材質に戻す").clicked() {
                    o.draft_material = None;
                    patch = Some(None);
                }
            }
        }
        if let Some(m) = patch {
            self.patch("材質を変更", &node.id, NodePatch { material: Some(m), ..Default::default() });
        }
    }

    fn facts(&mut self, ui: &mut egui::Ui, r: &Revision) {
        let m = &r.measurement;
        section(ui, "計測");
        egui::Grid::new("facts").num_columns(2).spacing([14.0, 3.0]).show(ui, |ui| {
            for (k, v) in [
                ("モデルの寸法", format!("{:.4} × {:.4} × {:.4} m", m.size[0], m.size[1], m.size[2])),
                ("三角形 / 頂点", format!("{} / {}", m.triangles, m.vertices)),
                ("表面積", format!("{:.4} m²", m.area)),
                ("体積", m.volume.map_or("開いた形のため算出せず".into(), |v| format!("{v:.4} m³"))),
                ("部品", m.parts.to_string()),
                (
                    "ソリッドの体積",
                    r.solid.as_ref().map_or("なし (メッシュのみ)".into(), |s| format!("{:.6} m³ (面 {})", s.volume, s.faces)),
                ),
            ] {
                ui.label(RichText::new(k).color(MUTED));
                ui.label(v);
                ui.end_row();
            }
        });
        section(ui, "検証");
        let (t, c) = status(r.status);
        egui::CollapsingHeader::new(RichText::new(format!("{t} ({} 項目)", r.checks.len())).color(c))
            .id_salt(&r.id)
            .default_open(r.status == CheckStatus::Fail)
            .show(ui, |ui| {
                for c in &r.checks {
                    let (mark, col) = match c.status {
                        CheckStatus::Pass => ("合格", GOOD),
                        CheckStatus::Fail => ("不合格", BAD),
                        CheckStatus::Unverified => ("未検証", WARN),
                    };
                    ui.label(RichText::new(format!("{mark}　{}", c.title)).color(col).size(12.5)).on_hover_text(&c.detail);
                }
            });
        for w in &r.warnings {
            ui.label(RichText::new(w).color(WARN).size(12.0));
        }
        section(ui, "作られ方");
        ui.label(format!("{} {}　r{}", engine_name(&r.provenance.engine), r.provenance.engine_version, r.number));
        if let Some(p) = &r.provenance.prompt {
            ui.label(RichText::new(format!("依頼: {p}")).size(12.5));
        }
        for f in &r.files {
            let role = match f.role {
                FileRole::Source => "原本",
                FileRole::Solid => "ソリッド",
                FileRole::Display => "表示用",
            };
            ui.label(RichText::new(format!("{role}: {} ({} KB)", f.name, f.bytes.div_ceil(1024))).color(MUTED).size(12.0))
                .on_hover_text(format!("SHA-256 {}", f.sha256));
        }
        egui::CollapsingHeader::new("生成パラメーター").id_salt((&r.id, "params")).show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(serde_json::to_string_pretty(&outline(r.provenance.params.clone())).unwrap_or_default())
                        .monospace()
                        .size(11.0),
                )
                .wrap(),
            );
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("Blender で描く").on_hover_text("Cycles で描いた画像を derived/ に保存する").clicked() {
                let p: RenderParams = serde_json::from_value(json!({"revision_id": r.id, "yaw_deg": self.view.camera.yaw.to_degrees(), "pitch_deg": self.view.camera.pitch.to_degrees().clamp(-89.0, 89.0)})).expect("defaults");
                self.act("描画", |k, s, _| k.render(s, p, JobOptions::default()));
            }
            if r.files.iter().any(|f| f.name.ends_with(".blend")) && ui.button("Blender で開く").on_hover_text("原本の複製を開く。直したものは「取り込む」で戻せる").clicked()
                && let Some(v) = self.act("Blender で開く", |k, s, _| k.open_in_blender(s, &r.id)) {
                    self.say(format!("複製 {} を開きました", v["work_copy"].as_str().unwrap_or("")), GOOD);
                }
        });
    }

    /// 決めて、書き出して、棚へ送るまで (ADR 0017)。決めても送らない。送るのは「棚へ送る」を押したときだけ。
    pub fn final_ui(&mut self, ui: &mut egui::Ui, r: &Revision) {
        let Some(o) = &self.open else { return };
        let Some(d) = o.finals.get(&r.asset_id).cloned() else { return };
        let mut mine = false;
        let (mut text, mut color) = ("まだ決めていません".to_string(), MUTED);
        match &d.last {
            Err(e) => (text, color) = (e.message.clone(), BAD),
            Ok(f) => {
                if let Some(id) = f.as_ref().and_then(|f| f.revision_id.as_ref()) {
                    mine = *id == r.id;
                    let name = o.revision(id).map_or("記録にない版".into(), |x| format!("r{}", x.number));
                    (text, color) = (format!("決定版は {name}"), if mine { GOOD } else { WARN });
                }
            }
        }
        let first = |j: &&Job| j.kind == "review" && j.params["revision_ids"][0] == r.id.as_str();
        let running = o.jobs.iter().filter(first).any(|j| !j.status.is_done());
        let job =
            o.jobs.iter().filter(|j| can_share(j, &r.id) && first(j)).max_by(|a, b| a.created_at.cmp(&b.created_at)).map(|j| j.id.clone());
        let on_shelf = self.on_shelf(&r.asset_id);
        let number = |ui: &mut egui::Ui, n: &str, done: bool| {
            ui.label(RichText::new(n).color(if done { GOOD } else { ACCENT }).strong());
        };

        ui.horizontal_wrapped(|ui| {
            number(ui, "1", mine);
            ui.label(RichText::new(text).color(color));
            if mine {
                if ui
                    .small_button("決定版を外す")
                    .on_hover_text("棚へ送ったものは残ります。棚からは「スマホへ送る」の窓で外せます")
                    .clicked()
                {
                    self.decide(false);
                }
            } else if ui.button("この版を決定版にする").on_hover_text("1 モデルに 1 つ。決めるだけで、送信はしない").clicked()
            {
                self.decide(true);
            }
        });
        ui.horizontal_wrapped(|ui| {
            number(ui, "2", job.is_some());
            if running {
                ui.spinner();
                ui.label("書き出しています");
            } else if job.is_some() {
                ui.label(RichText::new("書き出し済み").color(GOOD));
            } else if ui
                .add_enabled(mine, egui::Button::new("スマホ用に書き出す"))
                .on_hover_text("全周の画像と回せる 3D を 1 つのファイルにする。送信はしない")
                .on_disabled_hover_text("先に、この版を決定版にしてください")
                .clicked()
            {
                self.export_for_phone(vec![r.id.clone()]);
            }
        });
        ui.horizontal_wrapped(|ui| {
            number(ui, "3", on_shelf == Some(r.number.into()));
            if self.phone.on {
                let why = if !mine {
                    "先に、この版を決定版にしてください"
                } else {
                    "先に「スマホ用に書き出す」で書き出してください"
                };
                let b = ui.add_enabled(!self.phone.busy && mine && job.is_some(), egui::Button::new("棚へ送る"));
                if b.on_disabled_hover_text(why).on_hover_text("人が外すまで、スマホの棚に置く").clicked()
                    && let Some(job) = job
                {
                    self.shelve(ui.ctx(), job);
                }
                if let Some(n) = on_shelf {
                    ui.label(RichText::new(format!("棚には r{n}")).color(MUTED).size(12.0));
                }
            } else {
                ui.label("棚へ送る");
                if ui.button("宛先を設定する").on_hover_text("自分の預かり先を登録すると、送れるようになる").clicked()
                {
                    self.page = Some(Page::Phone);
                }
            }
        });
    }

    /// 選んでいるモデルの今の版を、決定版にする・外す。
    pub fn decide(&mut self, on: bool) {
        let Some(o) = &self.open else { return };
        let Some((asset, rev)) = o.node().and_then(|n| o.current(n)).map(|r| (r.asset_id.clone(), r.id.clone())) else { return };
        let Some(seq) = o.finals.get(&asset).map(|d| d.seq) else { return };
        if let Some(f) = self.act("決定版", |k, s, _| k.set_final(s, &asset, on.then_some(rev.as_str()), seq))
            && let Some(o) = &mut self.open
        {
            o.finals.insert(asset, crate::watch::Decision { seq: f.seq, last: Ok(Some(f)) });
        }
    }

    fn export_for_phone(&mut self, ids: Vec<String>) {
        let p: ReviewParams = serde_json::from_value(json!({"revision_ids": ids})).expect("defaults");
        self.act("スマホ用に書き出す", |k, s, _| k.export_review(s, p, JobOptions::default()).map(drop));
    }

    /// 期限付きで見せて、返事をもらう。
    fn reviews(&mut self, ui: &mut egui::Ui, r: &Revision) {
        section(ui, "期限付きのレビュー");
        ui.label(RichText::new("決める前の版を 7 日だけ見せて、コメントをもらいます。").color(MUTED).size(12.0));
        if let Some(o) = &self.open {
            for v in o.reviews.iter().filter(|v| v.reply.revision_id == r.id) {
                use kai_core::review::Verdict;
                let (t, c) = match v.reply.verdict {
                    Verdict::Accept => ("採用", GOOD),
                    Verdict::Revise => ("直す", WARN),
                    Verdict::Hold => ("保留", MUTED),
                };
                ui.label(RichText::new(t).color(c));
                for (i, m) in v.reply.comments.iter().enumerate() {
                    ui.add(egui::Label::new(format!("{}. {}", i + 1, m.text)).wrap());
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("レビュー用に書き出す")
                .on_hover_text("この版 (比較中なら 2 つ) を、全周の画像付きの HTML にする。送信はしない")
                .clicked()
            {
                let other = self.open.as_ref().and_then(|o| o.compare.as_ref()).map(|c| c.1.clone()).filter(|b| *b != r.id);
                self.export_for_phone(std::iter::once(r.id.clone()).chain(other).collect());
            }
            let ready = self
                .phone
                .on
                .then(|| self.open.as_ref()?.jobs.iter().filter(|j| can_share(j, &r.id)).max_by(|a, b| a.created_at.cmp(&b.created_at)))
                .flatten();
            if let Some(job) = ready.map(|j| j.id.clone())
                && ui
                    .add_enabled(!self.phone.busy, egui::Button::new("レビューを送る"))
                    .on_hover_text("この版の最新の書き出しを、自分用の預かり先へ送る")
                    .clicked()
            {
                self.share(ui.ctx(), job);
            }
            if ui.button("返事を貼る").clicked() {
                self.reply = Some(String::new());
            }
        });
    }

    fn compare_ui(&mut self, ui: &mut egui::Ui) {
        let Some(o) = &mut self.open else { return };
        let Some((a, b, _)) = o.compare.clone() else { return };
        section(ui, "比較");
        let mut close = false;
        let mut refit = false;
        ui.horizontal(|ui| {
            if let Some(c) = &mut o.compare {
                refit |= ui.selectable_value(&mut c.2, Compare::SideBySide, "並べる").changed();
                refit |= ui.selectable_value(&mut c.2, Compare::Overlay, "重ねる").changed();
            }
            close = ui.button("比較を終える").clicked();
        });
        self.view.fit |= refit;
        if let (Some(x), Some(y)) = (o.revision(&a).cloned(), o.revision(&b).cloned()) {
            egui::Grid::new("compare").num_columns(4).spacing([12.0, 3.0]).striped(true).show(ui, |ui| {
                ui.label("");
                ui.strong(format!("r{}", x.number));
                ui.strong(format!("r{}", y.number));
                ui.strong("差");
                ui.end_row();
                let (p, q) = (&x.measurement, &y.measurement);
                let mut row = |k: &str, a: f64, b: f64, d: usize| {
                    ui.label(RichText::new(k).color(MUTED));
                    ui.label(format!("{a:.d$}"));
                    ui.label(format!("{b:.d$}"));
                    ui.label(RichText::new(format!("{:+.d$}", b - a)).color(if a == b { MUTED } else { ACCENT }));
                    ui.end_row();
                };
                for (i, k) in ["X (m)", "Y (m)", "Z (m)"].iter().enumerate() {
                    row(k, p.size[i].into(), q.size[i].into(), 3);
                }
                row("面積 (m²)", p.area, q.area, 3);
                if let (Some(a), Some(b)) = (p.volume, q.volume) {
                    row("体積 (m³)", a, b, 3);
                }
                row("三角形", p.triangles as f64, q.triangles as f64, 0);
            });
            ui.label(
                RichText::new(if kai_core::geom::measure::same_materials(&x.measurement.materials, &y.measurement.materials) {
                    "材質は同じ"
                } else {
                    "材質が違う"
                })
                .size(12.5),
            );
        }
        if close {
            o.compare = None;
        }
    }

    /// 縮めているときも、広げているときも出る 1 行。
    fn bottom_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            let empty = vec![];
            let jobs = self.open.as_ref().map_or(&empty, |o| &o.jobs);
            let running = jobs.iter().filter(|j| !j.status.is_done()).count();
            let tab = if running > 0 { format!("処理 ({running} 実行中)") } else { "処理".into() };
            let (text, color) = match (jobs.iter().find(|j| !j.status.is_done()), jobs.first()) {
                (Some(j), _) => {
                    let done = j.progress.map_or(String::new(), |p| format!(" {:.0} %", p * 100.0));
                    (format!("{}{done}　{}", job_name(j), j.message), ACCENT)
                }
                (None, Some(j)) if j.status == JobStatus::Failed => (format!("{} が失敗しました: {}", job_name(j), j.message), BAD),
                _ => ("動いている処理はありません".into(), MUTED),
            };
            for (t, name) in [(Tab::Jobs, tab.as_str()), (Tab::Motion, "動き"), (Tab::History, "履歴"), (Tab::Measure, "計測")] {
                if ui.add(egui::Button::selectable(self.bottom && self.tab == t, name)).clicked() {
                    // 開いているものをもう一度押すと縮む
                    self.bottom = !(self.bottom && self.tab == t);
                    self.tab = t;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(if self.bottom { "縮める" } else { "広げる" }).on_hover_text("Ctrl+J").clicked() {
                    self.bottom ^= true;
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(text).color(color).size(12.5)).truncate());
                });
            });
        });
    }

    fn bottom(&mut self, ui: &mut egui::Ui) {
        ui.allocate_ui(egui::vec2(ui.available_width(), 28.0), |ui| self.bottom_bar(ui));
        ui.separator();
        egui::ScrollArea::vertical().id_salt(("bottom", self.tab as u8)).auto_shrink(false).show(ui, |ui| match self.tab {
            Tab::Jobs => self.jobs(ui),
            Tab::Motion if self.stage != Stage::Modeling => self.world_motion(ui),
            Tab::Motion => self.motion(ui),
            Tab::History => self.history_panel(ui),
            Tab::Measure => self.measure_panel(ui),
        });
    }

    fn jobs(&mut self, ui: &mut egui::Ui) {
        let Some(o) = &self.open else { return };
        if o.jobs.is_empty() {
            ui.label(
                RichText::new(
                    "まだ処理はありません。部品の生成、.blend の取り込み、スマホ用の書き出しなど、時間のかかる仕事がここに並びます。",
                )
                .color(MUTED),
            );
        }
        let (mut cancel, mut retry, mut show, mut engines, mut play) = (None, None, None, false, None);
        for j in o.jobs.iter().take(50) {
            let failed = j.status.is_done() && j.status != JobStatus::Succeeded;
            ui.horizontal_wrapped(|ui| {
                let (t, c) = match j.status {
                    JobStatus::Queued => ("待機", MUTED),
                    JobStatus::Running => ("実行中", ACCENT),
                    JobStatus::Succeeded => ("完了", GOOD),
                    JobStatus::Failed => ("失敗", BAD),
                    JobStatus::Cancelled => ("中止", WARN),
                    JobStatus::Interrupted => ("中断", WARN),
                };
                ui.add_sized([48.0, 20.0], egui::Label::new(RichText::new(t).color(c)));
                ui.label(job_name(j));
                let took =
                    j.elapsed_ms.filter(|_| j.status.is_done()).map_or(String::new(), |ms| format!("　{:.1} 秒", ms as f64 / 1000.0));
                let when = kai_core::time::local(&j.created_at);
                ui.label(RichText::new(format!("{}　{when}{took}", origin_name(&j.origin))).color(MUTED).size(12.0));
                if !j.status.is_done() {
                    let bar = egui::ProgressBar::new(j.progress.unwrap_or(0.0)).desired_width(160.0).fill(Color32::from_rgb(60, 126, 143));
                    ui.add(bar.show_percentage());
                    if ui.small_button("中止").clicked() {
                        cancel = Some(j.id.clone());
                    }
                    ui.label(&j.message);
                }
                let asked = j.kind == kai_core::asks::KIND;
                if let Some(r) = j.result.as_ref().filter(|_| asked) {
                    ui.label(format!("{}・{}", r["world"].as_str().unwrap_or(""), r["place"].as_str().unwrap_or("")));
                }
                if failed && !asked && ui.small_button("処理をやり直す").on_hover_text("同じ内容で、新しい処理として始める").clicked()
                {
                    retry = Some(j.id.clone());
                }
                if failed && j.error.as_ref().is_some_and(|e| e.code == "engine_unavailable") && ui.small_button("エンジンの設定").clicked()
                {
                    engines = true;
                }
                if let Some(m) = (j.kind == "movie").then_some(j.result.as_ref()).flatten() {
                    let video = m["format"] == "mp4";
                    if ui.small_button(if video { "動画を開く" } else { "連番を開く" }).clicked() {
                        play = Some(j.id.clone());
                    }
                    let (w, h, n) = (&m["width"], &m["height"], &m["frames"]);
                    let about = format!("{:.2} 秒　{n} 枚　{w} × {h}", m["seconds"].as_f64().unwrap_or(0.0));
                    ui.label(RichText::new(about).color(MUTED).size(12.0));
                    if !video {
                        ui.label(RichText::new("Blender が無いので、画像の連番です").color(WARN).size(12.0));
                    }
                }
                if let Some(path) = j.result.as_ref().and_then(|r| r["path"].as_str())
                    && ui.small_button("場所を開く").on_hover_text(path).clicked()
                {
                    show = Some(path.to_string());
                }
            });
            if failed {
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(56.0);
                    ui.label(RichText::new(&j.message).size(12.5));
                    let code = match j.status {
                        JobStatus::Interrupted => "interrupted",
                        JobStatus::Cancelled => "cancelled",
                        _ => j.error.as_ref().map_or("", |e| e.code.as_str()),
                    };
                    ui.label(
                        RichText::new(format!(
                            "→ {}",
                            if j.kind == kai_core::asks::KIND {
                                "スマホの「依頼」から、やり直せます"
                            } else {
                                next_step(code)
                            }
                        ))
                        .color(ACCENT)
                        .size(12.5),
                    );
                });
            }
        }
        if let Some(id) = cancel {
            self.act("中止", |_, s, _| s.request_cancel(&id));
        }
        if let Some(id) = retry {
            self.act("やり直し", |k, s, _| k.retry(s, &id, None));
        }
        if let Some(id) = play {
            self.act("動画を開く", |k, s, _| k.open_movie(s, &id));
        }
        if let Some(p) = show {
            self.act("場所を開く", |k, s, _| k.show_file(s, &p));
        }
        if engines {
            self.page = Some(Page::Engines);
        }
    }

    fn motion(&mut self, ui: &mut egui::Ui) {
        let Some(o) = &mut self.open else { return };
        let end = o.duration().max(5.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(o.duration() > 0.0, egui::Button::new(if o.playing { "停止" } else { "再生" })).clicked() {
                o.playing ^= true;
            }
            if ui.button("最初へ").clicked() {
                o.time = 0.0;
                o.playing = false;
            }
            ui.spacing_mut().slider_width = (ui.available_width() - 90.0).max(80.0);
            ui.add(egui::Slider::new(&mut o.time, 0.0..=end).suffix(" 秒").max_decimals(2));
        });
        let Some(node) = o.node().cloned() else {
            ui.label(RichText::new("モデルを選ぶと、位置・回転・拡大のキーを記録できます。").color(MUTED));
            return;
        };
        let (time, mut keys) = (o.time, node.keyframes.clone());
        let mut commit = false;
        let mut settle = None;
        ui.horizontal(|ui| {
            if ui.button(format!("{time:.2} 秒に、右の欄の姿勢を記録")).clicked() {
                keys.push(Keyframe { time, transform: node.transform, ease: Default::default() });
                commit = true;
            }
            if !keys.is_empty()
                && ui.button("この時刻の姿勢を右の欄へ").clicked()
                && let Some(t) = sample(&keys, time)
            {
                settle = Some(t);
            }
        });
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for (i, k) in node.keyframes.iter().enumerate() {
                let p = k.transform.translation;
                if ui.button(format!("{:.2} 秒 ({:.2}, {:.2}, {:.2})  消す", k.time, p[0], p[1], p[2])).clicked() {
                    remove = Some(i);
                }
            }
        });
        if settle.is_some() {
            self.patch("姿勢を変更", &node.id, NodePatch { transform: settle, ..Default::default() });
        }
        if let Some(i) = remove {
            keys.remove(i);
            commit = true;
        }
        if commit {
            self.patch("動きを変更", &node.id, NodePatch { keyframes: Some(keys), ..Default::default() });
        }
    }

    pub fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(mut text) = self.reply.take() {
            let (mut keep, mut go) = (true, false);
            window("スマホの返事を貼る").show(ctx, |ui| {
                ui.label(RichText::new("スマホの「返事をコピー」の文字を、そのまま貼ってください").color(MUTED));
                egui::ScrollArea::vertical()
                    .max_height(220.0)
                    .show(ui, |ui| ui.add(egui::TextEdit::multiline(&mut text).desired_width(420.0).desired_rows(8)));
                ui.horizontal(|ui| {
                    go = ui.button("受け取る").clicked();
                    keep = !ui.button("やめる").clicked();
                });
            });
            if go && let Some(r) = self.act("返事を受け取る", |k, s, _| k.import_review(s, &text)) {
                self.say(format!("コメント {} 件を受け取りました", r.reply.comments.len()), GOOD);
                keep = false;
            }
            if keep {
                self.reply = Some(text);
            }
        }
        if let Some(mut name) = self.new_name.take() {
            let (mut keep, mut go) = (true, false);
            window("新しい作品").show(ctx, |ui| {
                ui.label(RichText::new(format!("保存先: {}", kai_core::relocate::short(&self.kai.workspace))).color(MUTED));
                let r = ui.add(egui::TextEdit::singleline(&mut name).hint_text("名前").desired_width(360.0));
                if name.is_empty() {
                    r.request_focus();
                }
                go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    go |= ui.button("作る").clicked();
                    keep = !ui.button("やめる").clicked();
                });
            });
            if keep {
                self.new_name = Some(name.clone());
            }
            if go {
                let r = self.kai.create_project(name.trim());
                self.open_store(ctx, r);
            }
        }
        if let Some(mut f) = self.part_form.take() {
            let (mut keep, mut go) = (true, false);
            window("部品を作る").show(ctx, |ui| {
                let ready =
                    |id: &str| self.engines.as_array().is_none_or(|a| a.iter().any(|e| e["id"] == id && e["status"] == "available"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut f.solid, false, "Blender").on_hover_text("自由な形と材質。編集できる .blend が残る");
                    ui.selectable_value(&mut f.solid, true, "SolidCraft").on_hover_text("厳密な寸法のソリッド。CAD の原本と STEP が残る");
                });
                if !ready(if f.solid { "solidcraft" } else { "blender" }) {
                    ui.colored_label(WARN, "このエンジンが見つかりません。設定の「エンジン」に理由が出ています");
                }
                ui.text_edit_singleline(&mut f.name);
                ui.horizontal(|ui| {
                    for (s, n) in [
                        (Shape::Box, "箱"),
                        (Shape::Sphere, "球"),
                        (Shape::Cylinder, "円柱"),
                        (Shape::Cone, "円錐"),
                        (Shape::Torus, "ドーナツ"),
                    ] {
                        ui.selectable_value(&mut f.shape, s, n);
                    }
                });
                xyz(ui, "寸法", &mut f.size, 0.01, "");
                ui.add(egui::Slider::new(&mut f.bevel, 0.0..=0.5).text("角の丸め (m)"));
                material_ui(ui, &mut f.material);
                ui.horizontal(|ui| {
                    go = ui.button("作る").clicked();
                    keep = !ui.button("やめる").clicked();
                });
            });
            if go {
                let part = PartSpec {
                    name: f.name.clone(),
                    shape: f.shape,
                    size: f.size,
                    loft: None,
                    location: [0.0, f.size[1] / 2.0, 0.0],
                    rotation_deg: [0.0; 3],
                    segments: 48,
                    bevel: (f.bevel > 0.0).then_some(Bevel { width: f.bevel, segments: 4 }),
                    cuts: vec![],
                    material: f.material.clone(),
                };
                let p = GenerateParams {
                    name: Some(f.name.clone()),
                    asset_id: None,
                    edits: vec![],
                    parts: vec![part],
                    prompt: None,
                    note: Some("画面から作成".into()),
                };
                if self
                    .act("外部エンジンで生成", |k, s, _| {
                        if f.solid { k.generate_solid(s, p, JobOptions::default()) } else { k.generate(s, p, JobOptions::default()) }
                    })
                    .is_some()
                {
                    self.show_jobs();
                    keep = false;
                }
            }
            if keep {
                self.part_form = Some(f);
            }
        }
    }

    pub fn toasts(&mut self, ctx: &egui::Context) {
        self.notes.retain(|n| n.at.elapsed().as_secs() < 8);
        if self.notes.is_empty() {
            return;
        }
        // 開いた下欄の計測値・履歴・処理結果を隠さない。
        let above = if self.bottom && !self.home && self.page.is_none() && self.view.rect.is_positive() {
            (ctx.content_rect().bottom() - self.view.rect.bottom() + 12.0).max(56.0)
        } else {
            56.0
        };
        egui::Area::new(egui::Id::unique("toasts")).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -above]).interactable(false).show(
            ctx,
            |ui| {
                for n in &self.notes {
                    egui::Frame::popup(ui.style()).stroke((1.0, n.color)).show(ui, |ui| {
                        ui.set_max_width(520.0);
                        ui.label(&n.text);
                    });
                }
            },
        );
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }
}
