use crate::app::{ACCENT, App, BAD, Compare, GOOD, MUTED, Msg, WARN, origin_name};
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
    Jobs,
    Motion,
    Engines,
}

pub struct PartForm {
    solid: bool,
    name: String,
    shape: Shape,
    size: [f32; 3],
    bevel: f32,
    material: Material,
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
        "world_render" => "Cycles との比較",
        _ => "ジョブ",
    }
}

fn status(s: CheckStatus) -> (&'static str, Color32) {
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

pub fn section(ui: &mut egui::Ui, t: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(t).color(MUTED).size(12.0));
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
        egui::Panel::top("top").exact_size(46.0).show(ui, |ui| self.top(ui));
        if self.open.is_none() {
            return;
        }
        egui::Panel::bottom("bottom").resizable(true).default_size(176.0).size_range(90.0..=420.0).show(ui, |ui| self.bottom(ui));
        egui::Panel::left("left").resizable(true).default_size(262.0).size_range(200.0..=420.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match self.stage {
                Stage::Modeling => self.left(ui),
                Stage::World => self.world_left(ui),
                Stage::Cinema => self.cinema_left(ui),
            });
        });
        egui::Panel::right("right").resizable(true).default_size(306.0).size_range(270.0..=460.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match self.stage {
                Stage::Modeling => self.inspector(ui),
                _ => self.world_inspector(ui),
            });
        });
    }

    fn top(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal_centered(|ui| {
            ui.label(RichText::new("界").size(24.0).strong());
            let (title, can_undo, can_redo) = self.open.as_ref().map_or((String::new(), false, false), |o| {
                (o.snap.project.name.clone(), o.snap.state.parent.is_some(), !o.snap.project.redo.is_empty())
            });
            ui.label(RichText::new(title).size(15.0));
            ui.separator();
            for (s, name, tip) in [
                (Stage::Modeling, "造形", "モデルを作り、測り、版を比べる"),
                (Stage::World, "世界", "モデルを地形に並べ、空と光を決める"),
                (Stage::Cinema, "撮影", "カメラを置いて撮る"),
            ] {
                if ui.add_enabled(self.open.is_some(), egui::Button::selectable(self.stage == s, name)).on_hover_text(tip).clicked() {
                    self.stage = s;
                }
            }
            ui.separator();
            if ui.button("新規").clicked() {
                self.new_name = Some(String::new());
            }
            if ui.button("開く").clicked() {
                self.show_open = Some(self.kai.list_projects().unwrap_or_default());
            }
            let open = self.open.is_some();
            if ui.add_enabled(open, egui::Button::new("取り込み")).on_hover_text(".glb / .blend を複製して取り込む").clicked()
            {
                let (tx, ctx) = (self.tx.clone(), ctx.clone());
                std::thread::spawn(move || {
                    if let Some(p) = rfd::FileDialog::new().add_filter("3D モデル", &["glb", "blend"]).pick_file() {
                        let _ = tx.send(Msg::Import(p));
                        ctx.request_repaint();
                    }
                });
            }
            if ui.add_enabled(open, egui::Button::new("書き出し")).on_hover_text("シーン全体を GLB で exports/ に書き出す").clicked()
            {
                let file = format!("scene-{}.glb", kai_core::time::now().replace(':', ""));
                if let Some(v) = self.act("書き出し", |k, s, _| k.export_scene(s, &file)) {
                    self.say(format!("{} に書き出しました", v["path"].as_str().unwrap_or("")), GOOD);
                    for w in v["warnings"].as_array().into_iter().flatten().take(3) {
                        self.say(w.as_str().unwrap_or("").to_string(), WARN);
                    }
                }
            }
            if ui.button("スマホ").on_hover_text("自分用の預かり先と、登録したスマホ").clicked() {
                self.open_phone(&ctx);
            }
            ui.separator();
            let (can_undo, can_redo) = if self.stage == Stage::Modeling { (can_undo, can_redo) } else { self.world_can_step() };
            let key = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, k)) && !ctx.egui_wants_keyboard_input();
            let (z, y) = (key(egui::Key::Z), key(egui::Key::Y));
            if ui.add_enabled(can_undo, egui::Button::new("元に戻す")).clicked() || (z && can_undo) {
                match self.stage {
                    Stage::Modeling => drop(self.act("元に戻す", |k, s, e| k.undo(s, e.base_generation))),
                    _ => self.world_undo(),
                }
            }
            if ui.add_enabled(can_redo, egui::Button::new("やり直す")).clicked() || (y && can_redo) {
                match self.stage {
                    Stage::Modeling => drop(self.act("やり直す", |k, s, e| k.redo(s, e.base_generation))),
                    _ => self.world_redo(),
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for e in self.engines.as_array().into_iter().flatten().rev() {
                    let (c, note) = match e["status"].as_str() {
                        Some("available") => (GOOD, e["version"].as_str().unwrap_or("")),
                        Some("unavailable") => (BAD, "使えません"),
                        _ => (MUTED, "未実装"),
                    };
                    ui.label(RichText::new(format!("{} {note}", e["name"].as_str().unwrap_or(""))).color(c).size(12.0))
                        .on_hover_text(e["reason"].as_str().unwrap_or("使えます"));
                    ui.add_space(4.0);
                }
            });
        });
    }

    fn left(&mut self, ui: &mut egui::Ui) {
        section(ui, "シーン");
        let Some(o) = &self.open else { return };
        let nodes = o.snap.state.nodes.clone();
        if nodes.is_empty() {
            ui.label(RichText::new("まだ何もありません。下の「追加」から形を置くか、AI に頼んでください。").color(MUTED));
        }
        let mut click = None;
        let mut toggle = None;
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
                if ui.selectable_label(o.selected.as_ref() == Some(&n.id), &n.name).clicked() {
                    click = Some(n.id.clone());
                }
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
        if let Some((id, v)) = toggle {
            self.patch(if v { "表示" } else { "非表示" }, &id, NodePatch { visible: Some(v), ..Default::default() });
        }

        section(ui, "追加 (界のエンジン)");
        let mut add = None;
        ui.horizontal_wrapped(|ui| {
            for p in [
                Primitive::Box { size: [1.0; 3] },
                Primitive::Sphere { radius: 0.5, segments: 48 },
                Primitive::Cylinder { radius: 0.5, height: 1.0, segments: 48 },
                Primitive::Plane { size: [4.0, 4.0] },
            ] {
                if ui.button(p.label()).clicked() {
                    add = Some(p);
                }
            }
        });
        if let Some(p) = add {
            let t = Transform { translation: [0.0, p.nominal_size()[1] / 2.0, 0.0], ..Default::default() };
            let made = self.act(&format!("{}を追加", p.label()), |k, s, e| {
                k.create_primitive(
                    s,
                    e,
                    p.label(),
                    Recipe { primitive: p, material: Material::default() },
                    t,
                    About::note("基本形状を作成"),
                )
            });
            if let (Some(c), Some(o)) = (made, &mut self.open) {
                o.selected = c.node_id;
                self.view.fit = o.snap.state.nodes.len() == 1;
            }
        }
        section(ui, "追加 (外部エンジン)");
        if ui.button("部品を作る…").clicked() {
            self.part_form = Some(PartForm {
                solid: false,
                name: "部品".into(),
                shape: Shape::Box,
                size: [1.0; 3],
                bevel: 0.05,
                material: Material::default(),
            });
        }
        self.revisions(ui);
    }

    fn revisions(&mut self, ui: &mut egui::Ui) {
        let Some(o) = &self.open else { return };
        let Some(asset) = o.node().and_then(|n| o.asset(n.asset.as_ref()?)) else { return };
        section(ui, "リビジョン (元の版は消えません)");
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
                        RichText::new(format!(
                            "{:.3} × {:.3} × {:.3} m　{}",
                            s[0],
                            s[1],
                            s[2],
                            r.created_at.replace('T', " ").replace('Z', " UTC")
                        ))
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
            self.act("リビジョンを切り替え", |k, s, e| k.set_current(s, e, &asset_id, &id));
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
            section(ui, "インスペクター");
            ui.label(RichText::new("モデルを選ぶと、寸法・材質・由来・検証結果を確認できます。").color(MUTED));
            section(ui, "操作");
            for l in [
                "左ドラッグ: 回転",
                "右・中ドラッグ: 平行移動",
                "ホイール: 拡大・縮小",
                "F: 全体を表示　W: ワイヤー",
                "1 / 3 / 7: 正面 / 右 / 上　G: 移動",
            ] {
                ui.label(l);
            }
            return;
        };
        let rev = o.current(&node).cloned();
        if o.compare.is_some() {
            self.compare_ui(ui);
        }
        self.name_and_place(ui, &node);
        if let Some(r) = &rev {
            if let Some(recipe) = &r.recipe {
                self.recipe_ui(ui, node.asset.as_deref().unwrap_or(""), &r.id, recipe);
            }
            self.material_override(ui, &node, r);
            self.facts(ui, r);
            self.final_ui(ui, r);
            self.reviews(ui, r);
        }
        ui.add_space(12.0);
        if ui.button(RichText::new("シーンから外す").color(BAD)).on_hover_text("モデルと履歴は残ります。「元に戻す」で戻せます").clicked()
        {
            self.act("シーンから外す", |k, s, e| k.remove_node(s, e, &node.id));
            if let Some(o) = &mut self.open {
                o.selected = None;
                o.compare = None;
            }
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
        section(ui, "形状の寸法 (m)");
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
        section(ui, "由来");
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
            if r.files.iter().any(|f| f.name.ends_with(".blend")) && ui.button("Blender で開く").on_hover_text("原本の複製を開く。直したものは「取り込み」で戻せる").clicked()
                && let Some(v) = self.act("Blender で開く", |k, s, _| k.open_in_blender(s, &r.id)) {
                    self.say(format!("複製 {} を開きました", v["work_copy"].as_str().unwrap_or("")), GOOD);
                }
        });
    }

    /// 決定版と棚 (ADR 0017)。決めても送らない。送るのは「棚へ送る」を押したときだけ。
    fn final_ui(&mut self, ui: &mut egui::Ui, r: &Revision) {
        section(ui, "決定版");
        let Some(o) = &self.open else { return };
        let Some(d) = o.finals.get(&r.asset_id).cloned() else { return };
        let mut mine = false;
        match &d.last {
            Err(e) => {
                ui.add(egui::Label::new(RichText::new(&e.message).color(BAD)).wrap());
            }
            Ok(f) => match f.as_ref().and_then(|f| f.revision_id.as_ref()) {
                Some(id) => {
                    mine = *id == r.id;
                    let name = o.revision(id).map_or("記録にない版".into(), |x| format!("r{}", x.number));
                    ui.label(RichText::new(format!("決定版は {name}")).color(if mine { GOOD } else { WARN }));
                }
                None => {
                    ui.label(RichText::new("まだ決めていません").color(MUTED));
                }
            },
        }
        let job = o
            .jobs
            .iter()
            .filter(|j| can_share(j, &r.id) && j.params["revision_ids"][0] == r.id.as_str())
            .max_by(|a, b| a.created_at.cmp(&b.created_at))
            .map(|j| j.id.clone());
        let (mut set, mut send) = (None, None);
        ui.horizontal_wrapped(|ui| {
            if mine {
                if ui.button("決定版を外す").on_hover_text("棚へ送ったものは残ります。棚からは「スマホ」の窓で外せます").clicked()
                {
                    set = Some(None);
                }
            } else if ui.button("この版を決定版にする").on_hover_text("1 モデルに 1 つ。決めるだけで、送信はしない").clicked()
            {
                set = Some(Some(r.id.clone()));
            }
            if mine && self.phone.on {
                let b = ui.add_enabled(!self.phone.busy && job.is_some(), egui::Button::new("棚へ送る"));
                let b = b.on_disabled_hover_text("先に、この版を「スマホ用に書き出す」で書き出してください");
                if b.on_hover_text("人が外すまで、スマホの棚に置く").clicked() {
                    send = job;
                }
            }
        });
        if let Some(rev) = set
            && let Some(f) = self.act("決定版", |k, s, _| k.set_final(s, &r.asset_id, rev.as_deref(), d.seq))
            && let Some(o) = &mut self.open
        {
            o.finals.insert(r.asset_id.clone(), crate::watch::Decision { seq: f.seq, last: Ok(Some(f)) });
        }
        if let Some(job) = send {
            self.shelve(ui.ctx(), job);
        }
    }

    fn reviews(&mut self, ui: &mut egui::Ui, r: &Revision) {
        section(ui, "スマホのレビュー");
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
                .button("スマホ用に書き出す")
                .on_hover_text("この版 (比較中なら 2 つ) を、全周の画像付きの HTML にする。送信はしない")
                .clicked()
            {
                let other = self.open.as_ref().and_then(|o| o.compare.as_ref()).map(|c| c.1.clone()).filter(|b| *b != r.id);
                let ids: Vec<String> = std::iter::once(r.id.clone()).chain(other).collect();
                let p: ReviewParams = serde_json::from_value(json!({"revision_ids": ids})).expect("defaults");
                self.act("スマホ用に書き出す", |k, s, _| k.export_review(s, p, JobOptions::default()).map(drop));
            }
            let ready = self
                .phone
                .on
                .then(|| self.open.as_ref()?.jobs.iter().filter(|j| can_share(j, &r.id)).max_by(|a, b| a.created_at.cmp(&b.created_at)))
                .flatten();
            if let Some(job) = ready.map(|j| j.id.clone())
                && ui
                    .add_enabled(!self.phone.busy, egui::Button::new("スマホへ送る"))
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

    fn bottom(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let running = self.open.as_ref().map_or(0, |o| o.jobs.iter().filter(|j| !j.status.is_done()).count());
            ui.selectable_value(&mut self.tab, Tab::Jobs, if running > 0 { format!("ジョブ ({running} 実行中)") } else { "ジョブ".into() });
            ui.selectable_value(&mut self.tab, Tab::Motion, "動き");
            ui.selectable_value(&mut self.tab, Tab::Engines, "エンジン・AI 接続");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let s = self.view.stats();
                let mem = self.memory.1.map_or("-".into(), |m| format!("{} MB", m / 1024 / 1024));
                let t = format!(
                    "三角形 {}　描画 {}　形状の GPU メモリ {:.1} MB　界の RAM {mem}　描画の準備 {:.1} ms",
                    s.triangles,
                    s.draws,
                    s.geometry_bytes as f64 / 1048576.0,
                    self.view.cpu_ms
                );
                ui.label(RichText::new(t).color(MUTED).size(11.5));
            });
        });
        ui.separator();
        egui::ScrollArea::vertical().id_salt("bottom").auto_shrink(false).show(ui, |ui| match self.tab {
            Tab::Jobs => self.jobs(ui),
            Tab::Motion if self.stage != Stage::Modeling => self.world_motion(ui),
            Tab::Motion => self.motion(ui),
            Tab::Engines => self.engine_info(ui),
        });
    }

    fn jobs(&mut self, ui: &mut egui::Ui) {
        let Some(o) = &self.open else { return };
        if o.jobs.is_empty() {
            ui.label(RichText::new("外部エンジンのジョブはまだありません。").color(MUTED));
        }
        let (mut cancel, mut retry) = (None, None);
        for j in o.jobs.iter().take(50) {
            ui.horizontal(|ui| {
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
                ui.label(RichText::new(origin_name(&j.origin)).color(MUTED).size(12.0));
                if j.status.is_done() {
                    if let Some(ms) = j.elapsed_ms {
                        ui.label(RichText::new(format!("{:.1} 秒", ms as f64 / 1000.0)).color(MUTED));
                    }
                    let text = j.result.as_ref().and_then(|r| r["path"].as_str()).unwrap_or(if j.status == JobStatus::Succeeded {
                        ""
                    } else {
                        &j.message
                    });
                    ui.add(egui::Label::new(text).truncate()).on_hover_text(text);
                    if j.status != JobStatus::Succeeded && ui.small_button("やり直す").clicked() {
                        retry = Some(j.id.clone());
                    }
                } else {
                    ui.add(
                        egui::ProgressBar::new(j.progress.unwrap_or(0.0))
                            .desired_width(180.0)
                            .fill(Color32::from_rgb(60, 126, 143))
                            .show_percentage(),
                    );
                    if ui.small_button("中止").clicked() {
                        cancel = Some(j.id.clone());
                    }
                    ui.label(&j.message);
                }
            });
        }
        if let Some(id) = cancel {
            self.act("中止", |_, s, _| s.request_cancel(&id));
        }
        if let Some(id) = retry {
            self.act("やり直し", |k, s, _| k.retry(s, &id, None));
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
            if ui.button(format!("{time:.2} 秒に、インスペクターの姿勢を記録")).clicked() {
                keys.push(Keyframe { time, transform: node.transform });
                commit = true;
            }
            if !keys.is_empty()
                && ui.button("この時刻の姿勢をインスペクターへ").clicked()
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

    fn engine_info(&mut self, ui: &mut egui::Ui) {
        for e in self.engines.as_array().into_iter().flatten() {
            ui.horizontal(|ui| {
                ui.strong(e["name"].as_str().unwrap_or(""));
                ui.label(e["version"].as_str().or(e["reason"].as_str()).unwrap_or(""));
            });
        }
        if ui.button("エンジンを探し直す").clicked() {
            self.background(ui.ctx(), |k| Msg::Engines(k.engines()));
        }
        ui.label(format!("界の版: {}", kai_core::version()));
        self.connect_info(ui);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("AI が見られるのは、この保存先のプロジェクトだけです: {}", self.kai.workspace.display()))
                    .color(MUTED),
            );
            if ui.button("保存先を開く").clicked()
                && let Err(e) = self.kai.show_workspace()
            {
                self.say(e.message, BAD);
            }
        });
    }

    pub fn dialogs(&mut self, ctx: &egui::Context) {
        let window =
            |t: &str| egui::Window::new(t.to_owned()).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0]);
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
            window("新しいプロジェクト").show(ctx, |ui| {
                ui.label(RichText::new(format!("保存先: {}", self.kai.workspace.display())).color(MUTED));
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
        if let Some(list) = self.show_open.take().filter(|_| self.new_name.is_none()) {
            let mut keep = true;
            let mut pick = None;
            window("プロジェクトを開く").show(ctx, |ui| {
                ui.set_min_width(420.0);
                match self.kai.workspace_problem() {
                    Some(e) => {
                        ui.colored_label(WARN, e.message);
                    }
                    None if list.is_empty() => {
                        ui.label("まだプロジェクトがありません。");
                    }
                    None => {}
                }
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for p in &list {
                        let name = p["project"].as_str().unwrap_or("");
                        ui.horizontal(|ui| {
                            if ui.add_enabled(p["error"].is_null(), egui::Button::new(name)).clicked() {
                                pick = Some(name.to_string());
                            }
                            let note = p["error"]["message"]
                                .as_str()
                                .map_or_else(|| format!("モデル {}　{}", p["nodes"], p["updated_at"].as_str().unwrap_or("")), String::from);
                            ui.label(RichText::new(note).color(MUTED).size(12.0));
                        });
                    }
                });
                self.takeover_ui(ui);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("新しく作る").clicked() {
                        self.new_name = Some(String::new());
                    }
                    if ui.button("ほかのフォルダ…").clicked() {
                        let (tx, ctx) = (self.tx.clone(), ctx.clone());
                        std::thread::spawn(move || {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                let _ = tx.send(Msg::OpenFolder(p));
                                ctx.request_repaint();
                            }
                        });
                    }
                    if self.open.is_some() && ui.button("閉じる").clicked() {
                        keep = false;
                    }
                });
            });
            if keep {
                self.show_open = Some(list);
            }
            if let Some(n) = pick {
                let r = self.kai.open_project(&n);
                self.open_store(ctx, r);
            }
        }
        if let Some(mut f) = self.part_form.take() {
            let (mut keep, mut go) = (true, false);
            window("外部エンジンで部品を作る").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut f.solid, false, "Blender").on_hover_text("自由な形と材質。編集できる .blend が残る");
                    ui.selectable_value(&mut f.solid, true, "SolidCraft").on_hover_text("厳密な寸法のソリッド。CAD の原本と STEP が残る");
                });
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
                    self.tab = Tab::Jobs;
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
        egui::Area::new(egui::Id::unique("toasts")).anchor(egui::Align2::CENTER_TOP, [0.0, 100.0]).interactable(false).show(ctx, |ui| {
            for n in &self.notes {
                egui::Frame::popup(ui.style()).stroke((1.0, n.color)).show(ui, |ui| {
                    ui.set_max_width(520.0);
                    ui.label(&n.text);
                });
            }
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }
}
