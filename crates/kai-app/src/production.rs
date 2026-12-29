//! 詳細生成と仕上げの画面。ここではフォームだけを持ち、作品の処理は Service に渡す。
use crate::app::{ACCENT, App, MUTED, Msg, WARN};
use eframe::egui::{self, DragValue, RichText};
use kai_core::detail::DetailParams;
use kai_core::geom::detail::{Kind, Quality, Rule};
use kai_core::model::Revision;
use kai_core::world::{CineLens, FocusRack, ShotEstimate, ShotPlan, WorldRenderParams};
use kai_core::{Edit, KaiError, Result};

#[derive(Default)]
pub struct Surface {
    selected: String,
    source: String,
    rule: Rule,
    name: String,
}

impl Surface {
    fn from_revision(r: &Revision) -> Option<Self> {
        let data = &r.provenance.params;
        let (source, rule) = if data["generator"] == "surface_v1" {
            (data["revision_id"].as_str()?.to_owned(), serde_json::from_value(data["rule"].clone()).ok()?)
        } else {
            (r.id.clone(), Rule::default())
        };
        Some(Self { selected: r.id.clone(), source, rule, name: String::new() })
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    Draft,
    #[default]
    Preview,
    Film,
}
pub struct Print {
    pub finish: Finish,
    pub stop: f32,
    pub focus: f32,
    pub blades: u32,
    pub samples: u32,
    pub cpu: bool,
    pub full: bool,
    target: [f32; 3],
    shutter: f32,
    rack: bool,
    to_m: f32,
    estimate: Option<ShotEstimate>,
}
impl Default for Print {
    fn default() -> Self {
        Self {
            finish: Finish::Preview,
            stop: 2.8,
            focus: 10.0,
            blades: 7,
            samples: 128,
            cpu: true,
            full: false,
            target: [0.; 3],
            shutter: 180.,
            rack: false,
            to_m: 2.,
            estimate: None,
        }
    }
}

impl Print {
    fn optics(&self) -> CineLens {
        CineLens { f_stop: self.stop, focus_distance_m: self.focus, aperture_blades: self.blades }
    }
    fn size(&self) -> (u32, u32) {
        if self.full { (3840, 2160) } else { (1920, 1080) }
    }
    pub fn lens(&self, p: &mut WorldRenderParams) {
        p.lens = Some(self.optics());
        p.cpu = self.cpu;
        p.samples = self.samples;
        (p.width, p.height) = self.size();
    }
    fn ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for (q, title) in [(Finish::Draft, "制作用"), (Finish::Preview, "プレビュー"), (Finish::Film, "映画用")] {
                ui.selectable_value(&mut self.finish, q, title);
            }
        });
        let note = match self.finish {
            Finish::Draft => "界　640 × 360　構図の確認",
            Finish::Preview => "界　1920 × 1080　高品質",
            Finish::Film => "Cycles　レンズを通した静止画",
        };
        ui.label(RichText::new(note).size(12.).color(MUTED));
        if self.finish != Finish::Film {
            return;
        }
        egui::Grid::new("film-exposure").num_columns(2).show(ui, |ui| {
            ui.label("絞り");
            ui.add(DragValue::new(&mut self.stop).speed(0.1).range(0.5..=64.).prefix("F"));
            ui.end_row();
            ui.label("合焦距離");
            ui.add(DragValue::new(&mut self.focus).speed(0.05).range(0.001..=100000.).suffix(" m"));
            ui.end_row();
            ui.label("羽根");
            egui::ComboBox::from_id_salt("iris")
                .width(72.)
                .selected_text(if self.blades == 0 { "円形".into() } else { format!("{} 枚", self.blades) })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.blades, 0, "円形");
                    for i in 3..=16 {
                        ui.selectable_value(&mut self.blades, i, format!("{i} 枚"));
                    }
                });
            ui.end_row();
            ui.label("サンプル");
            ui.add(DragValue::new(&mut self.samples).range(1..=4096));
            ui.end_row();
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.full, false, "1920 × 1080");
            ui.selectable_value(&mut self.full, true, "3840 × 2160");
        });
        ui.checkbox(&mut self.cpu, "CPU で描く").on_hover_text("時間をかけて CPU を使う。GPU 使用中のほかの作業と分けたいときに。");
        ui.label(RichText::new("絞りはぼけに反映。露出はカメラの値を維持します。動画には適用されません。").size(12.).color(MUTED));
    }
}

pub type Answer = Option<Result<(String, bool)>>;

impl App {
    pub fn surface_ui(&mut self, ui: &mut egui::Ui, rev: &Revision) {
        egui::CollapsingHeader::new("表面のディテール").show(ui, |ui| {
            let Some(o) = self.open.as_mut() else { return };
            if o.surface.selected != rev.id {
                let Some(form) = Surface::from_revision(rev) else {
                    ui.label("元のルールを読み取れません");
                    return;
                };
                o.surface = form;
            }
            let source = o.surface.source.clone();
            let Some(original) = o.revision(&source) else {
                ui.label("元の版を確認できません");
                return;
            };
            let materials = original.measurement.materials.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
            let number = original.number;
            if source != rev.id {
                ui.label(RichText::new(format!("元の r{number} と保存したルールを再利用")).color(ACCENT));
            }
            let form = &mut o.surface;
            let rule = &mut form.rule;
            let mut name = "";
            ui.horizontal_wrapped(|ui| {
                for (kind, title) in [(Kind::Scale, "鱗"), (Kind::Tile, "瓦"), (Kind::Stone, "石"), (Kind::Grass, "草")] {
                    if ui.selectable_value(&mut rule.kind, kind, title).changed() {
                        rule.direction = if matches!(kind, Kind::Stone | Kind::Tile) { [0., -1., 0.] } else { [0., 0., -1.] };
                    }
                    if rule.kind == kind {
                        name = title
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (q, t) in [(Quality::Proxy, "代理"), (Quality::Preview, "標準"), (Quality::Film, "詳細")] {
                    ui.selectable_value(&mut rule.quality, q, t);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("間隔");
                ui.add(DragValue::new(&mut rule.spacing_m).speed(0.002).range(0.002..=100.).suffix(" m"));
                ui.label("シード");
                ui.add(DragValue::new(&mut rule.seed));
            });
            ui.add(egui::Slider::new(&mut rule.variation, 0.0..=1.).text("ばらつき"));
            egui::ComboBox::from_id_salt("surface-material")
                .selected_text(rule.material.as_deref().unwrap_or("全材質"))
                .width(152.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut rule.material, None, "全材質");
                    for m in materials {
                        ui.selectable_value(&mut rule.material, Some(m.clone()), m);
                    }
                });
            if rule.part.is_some() || rule.bounds_m.is_some() || rule.normal.is_some() {
                ui.label("元の部品・範囲・向きの制限を維持します");
                if ui.small_button("範囲の制限を外す").clicked() {
                    rule.part = None;
                    rule.bounds_m = None;
                    rule.normal = None;
                }
            }
            ui.add(
                egui::TextEdit::singleline(&mut form.name)
                    .hint_text(format!("モデル名（省略時は「{name}の層」）"))
                    .desired_width(ui.available_width()),
            );
            ui.label(RichText::new("別モデルとして追加します。元の版を保ち、追加は元に戻せます。").size(12.).color(MUTED));
            if ui.add_enabled(!self.production_pending, egui::Button::new("表面を生成")).clicked() {
                let params = DetailParams {
                    name: if form.name.trim().is_empty() { format!("{name}の層") } else { form.name.trim().into() },
                    revision_id: source,
                    rule: rule.clone(),
                    prompt: None,
                };
                let store = o.store.clone();
                let edit = Edit {
                    label: format!("{name}を生成"),
                    origin: "ui".into(),
                    base_generation: Some(o.snap.project.generation),
                    ..Default::default()
                };
                self.production_pending = true;
                self.say("表面の形と材質を作っています", ACCENT);
                self.background(ui.ctx(), move |k| {
                    Msg::Production(
                        store.root().to_path_buf(),
                        Some(k.mesh_detail(&store, &edit, params).map(|_| (format!("{name}を別モデルに追加しました"), false))),
                    )
                });
            }
        });
    }

    pub fn production_result(&mut self, answer: Answer) {
        self.production_pending = false;
        match answer {
            Some(Ok((text, warn))) => self.say(text, if warn { WARN } else { crate::app::GOOD }),
            Some(Err(e)) => self.say(e.message, crate::app::BAD),
            None => {}
        }
    }

    pub fn print_ui(&mut self, ui: &mut egui::Ui) {
        let Some(camera) = self.shot() else { return };
        self.studio.print.ui(ui);
        let ready = self.studio.can_print() && !self.production_pending;
        let film = self.studio.print.finish == Finish::Film;
        if film {
            egui::CollapsingHeader::new("構図とピントの試算").show(ui, |ui| self.shot_plan_ui(ui, &camera, ready));
        }
        ui.horizontal_wrapped(|ui| {
            let label = if film { "Cycles で撮影" } else { "静止画を撮る" };
            if ui.add_enabled(ready, egui::Button::new(label)).on_disabled_hover_text("保存・生成の完了を待ってください").clicked()
            {
                self.take_still(ui.ctx());
            }
            if !film
                && ui
                    .add_enabled(ready, egui::Button::new("Cycles で描いて比べる"))
                    .on_hover_text("同じカメラで界と Cycles の差を測る。レンズのぼけは付けません")
                    .clicked()
            {
                self.start_print(&camera, false);
            }
        });
    }

    fn shot_plan_ui(&mut self, ui: &mut egui::Ui, camera: &str, ready: bool) {
        let Some(loaded) = &self.studio.loaded else { return };
        let at = loaded.at.clone();
        let [start, end] = self.studio.span();
        let time = self.studio.sample_time();
        let fps = self.studio.movie.fps;
        let form = &mut self.studio.print;
        ui.label("目標点（世界の X・Y・Z、m）");
        ui.horizontal_wrapped(|ui| {
            for v in &mut form.target {
                ui.add(DragValue::new(v).speed(0.01).range(-100000.0..=100000.0));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{fps} fps　シャッター角"));
            ui.add(DragValue::new(&mut form.shutter).suffix("°").range(1.0..=360.0));
        });
        ui.checkbox(&mut form.rack, "動画の範囲でピント送りを試す");
        if form.rack {
            if time.is_none() {
                ui.label(RichText::new("停止中の原姿勢では試算できません。動きの時刻を選んでください。").size(12.).color(WARN));
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{start:.2}〜{end:.2} 秒の送り先"));
                ui.add(DragValue::new(&mut form.to_m).speed(0.05).suffix(" m").range(0.001..=100000.0));
            });
        }
        let (width, height) = form.size();
        let plan = ShotPlan {
            world_id: at.id,
            base_generation: at.generation,
            camera_id: camera.into(),
            width,
            height,
            time,
            lens: form.optics(),
            target_m: form.target,
            fps,
            shutter_deg: form.shutter,
            rack: form.rack.then_some(FocusRack { start, end, to_m: form.to_m }),
        };
        if ui.add_enabled(ready && (!form.rack || time.is_some()), egui::Button::new("このコマを試算")).clicked() {
            let result = self.act("構図とピントの試算", |k, s, _| {
                let r = k.plan_shot(s, plan.clone())?;
                if r.head != at.head {
                    return Err(KaiError::conflict("世界の版が変わりました"));
                }
                Ok(r)
            });
            self.studio.print.estimate = result;
        }
        let form = &mut self.studio.print;
        let Some(r) = form.estimate.as_ref().filter(|r| ready && r.plan == plan && r.head == at.head) else { return };
        ui.label(format!("横 {:.2}°　縦 {:.2}°", r.horizontal_fov_deg, r.vertical_fov_deg));
        ui.label(format!("軸深度 {:.3} m　{}", r.depth_m, if r.in_frame { "画枠内" } else { "画枠外" }));
        if let (Some([x, y]), Some(blur)) = (r.target_px, r.blur_diameter_px) {
            ui.label(format!("左上から ({x:.1}, {y:.1}) px\nぼけ径 {blur:.2} px"));
        }
        let far = r.dof_far_m.map_or_else(|| "∞".into(), |v| format!("{v:.3}"));
        ui.label(format!("被写界深度 {:.3}〜{far} m\nシャッター {:.2} ms", r.dof_near_m, r.shutter_s * 1000.0));
        ui.label(RichText::new(r.limitations).size(12.).color(MUTED));
        if form.rack && ui.button(format!("送りの {:.3} m を静止画に使う", r.lens.focus_distance_m)).clicked() {
            form.focus = r.lens.focus_distance_m;
            form.rack = false;
        }
        if let Some(m) = r.suggested_focus_m
            && ui.button(format!("目標点の {m:.3} m に合わせる")).clicked()
        {
            form.focus = m;
            form.rack = false;
        }
    }

    pub fn start_print(&mut self, camera: &str, film: bool) {
        let Some(loaded) = self.studio.loaded.as_ref() else { return };
        let mut p = self.studio.compared(&loaded.at.id, camera);
        if film {
            self.studio.print.lens(&mut p);
        }
        if self.act("Cycles で描く", |k, s, _| k.render_world(s, p, Default::default())).is_some() {
            self.show_jobs();
        }
    }

    pub fn unreal_ui(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("Unreal Engine と交換").show(ui, |ui| {
            ui.label(
                RichText::new("表示時刻の GLB と対応表を exports に保存します。外部送信も Editor の起動も行いません。")
                    .color(MUTED)
                    .size(12.0),
            );
            let (Some(loaded), Some(open)) = (self.studio.loaded.as_ref(), self.open.as_ref()) else { return };
            let (id, generation, t) = (loaded.at.id.clone(), loaded.at.generation, self.studio.sample_time());
            let ready = self.studio.can_print() && !self.production_pending;
            let store = open.store.clone();
            let still = ui.add_enabled(ready, egui::Button::new("Unreal 向けに書き出す")).clicked();
            let [start, end] = self.studio.span();
            let shot = self.shot().map(|camera_id| kai_core::unreal::Shot { camera_id, start, end, fps: self.studio.movie.fps });
            let sequence = ui
                .add_enabled(ready && shot.is_some() && end > start, egui::Button::new("動きも Sequencer に渡す"))
                .on_hover_text(format!(
                    "動画と同じ範囲 {start:.2}〜{end:.2} 秒、{} fps。カメラと動く配置を記録します",
                    self.studio.movie.fps
                ))
                .on_disabled_hover_text("カメラと再生範囲を選び、編集や再生を止めてください")
                .clicked();
            if still || sequence {
                let shot = if sequence { shot } else { None };
                self.production_pending = true;
                self.say("世界とモデルの対応表を作っています", ACCENT);
                self.background(ui.ctx(), move |k| {
                    Msg::Production(
                        store.root().to_path_buf(),
                        Some(k.export_shot(&store, &id, generation, if sequence { None } else { t }, shot.as_ref()).and_then(|v| {
                            let path = v["path"].as_str().ok_or_else(|| KaiError::corrupt("対応表の保存先がありません"))?;
                            let count = v["warnings"].as_array().map_or(0, Vec::len);
                            let opened = k.show_file(&store, path).is_ok();
                            Ok((
                                format!(
                                    "Unreal 用の対応表を保存しました。注意 {count} 件　{path}{}",
                                    if opened { "" } else { "（場所を開けませんでした）" }
                                ),
                                count > 0 || !opened,
                            ))
                        })),
                    )
                });
            } else if ui
                .add_enabled(ready, egui::Button::new("戻った検査結果を照合"))
                .on_hover_text("書き出したフォルダ内の result.json を選んで、位置、寸法、カメラの向きと画角を確認します")
                .clicked()
            {
                self.production_pending = true;
                self.background(ui.ctx(), move |k| {
                    let Some(path) = rfd::FileDialog::new().add_filter("検査結果", &["json"]).pick_file() else {
                        return Msg::Production(store.root().to_path_buf(), None);
                    };
                    Msg::Production(
                        store.root().to_path_buf(),
                        Some((|| {
                            let fail = || KaiError::invalid("この作品の exports/unreal-…/result.json を選んでください");
                            let key = path
                                .parent()
                                .and_then(|p| p.file_name())
                                .and_then(|s| s.to_str())
                                .and_then(|s| s.strip_prefix("unreal-"))
                                .ok_or_else(fail)?;
                            if key.len() != 64
                                || !key.bytes().all(|c| c.is_ascii_hexdigit())
                                || store.path(&format!("exports/unreal-{key}/result.json"))? != path
                            {
                                return Err(fail());
                            }
                            let v = k.inspect_unreal(&store, &id, key)?;
                            let delta = v["max_axis_delta_cm"].as_f64();
                            let size = delta.map_or("測定なし".into(), |d| format!("最大軸差 {d:.2} cm"));
                            let cams = v["cameras"].as_array().map_or(0, Vec::len);
                            let unseen = v["cameras_unmeasured"].as_u64().unwrap_or(0);
                            let max = v["cameras"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .flat_map(|c| {
                                    ["forward_deg", "up_deg", "vfov_delta_deg", "hfov_delta_deg"]
                                        .into_iter()
                                        .filter_map(move |k| c["cine"][k].as_f64())
                                })
                                .map(f64::abs)
                                .fold(0., f64::max);
                            Ok((
                                format!(
                                    "照合 {} 件、未照合 {} 件　{size}　Cine Camera {cams} 台・最大角度差 {max:.4}°・未計測 {unseen} 台",
                                    v["matched"], v["unmatched"]
                                ),
                                v["unmatched"] != 0 || delta.is_none_or(|d| d > 0.01) || unseen > 0 || max > 0.01,
                            ))
                        })()),
                    )
                });
            }
        });
    }
}
