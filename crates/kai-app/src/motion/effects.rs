//! 物理と VFX。計測と編集は MCP と同じ Service に渡し、窓では入力途中の値だけを持つ。
use crate::app::{App, MUTED, Msg, WARN};
use crate::world::{Pick, Stage};
use eframe::egui::{self, DragValue, Id, Ui};
use kai_core::{
    geom::impact::Preset,
    model::Node,
    motion::{BakeContact, Body, Contact, ContactReport},
    movie::frame_count,
    world::{Role, Usage, Weather, WorldOp, WorldState},
};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum EffectsTab {
    Contact,
    Body,
    Weather,
    Usage,
}

fn velocity(ui: &mut Ui, label: &str, value: &mut [f32; 3], limit: f32) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        for (v, axis) in value.iter_mut().zip(["X ", "Y ", "Z "]) {
            ui.add(DragValue::new(v).prefix(axis).speed(0.1).range(-limit..=limit).suffix(" m/s"));
        }
    });
}

fn weather_ui(ui: &mut Ui, id: Id, current: Weather, ready: bool) -> Option<WorldOp> {
    let mut w = ui.data_mut(|d| d.get_temp::<Weather>(id)).unwrap_or(current);
    ui.horizontal(|ui| {
        if ui.button("雪と横風").clicked() {
            w.wind_m_s = [1., 0., 0.];
            w.snowfall = 128;
            w.temperature_c = -5.;
        }
        if ui.button("既定値に戻す").clicked() {
            w = Weather::default();
        }
    });
    velocity(ui, "世界の風", &mut w.wind_m_s, 30.);
    ui.horizontal_wrapped(|ui| {
        ui.label("重力");
        ui.add(DragValue::new(&mut w.gravity_m_s2).speed(0.01).range(0.1..=30.).suffix(" m/s²"));
        ui.label("気温（記録のみ）");
        ui.add(DragValue::new(&mut w.temperature_c).speed(0.1).range(-100.0..=100.).suffix(" °C"));
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("降雪");
        ui.add(DragValue::new(&mut w.snowfall).range(0..=256).suffix(" 粒"));
        ui.label("乱数シード");
        ui.add(DragValue::new(&mut w.seed));
    });
    ui.colored_label(MUTED, "風は植生と飛散にも反映します。降雪は原点付近の試写用です。");
    ui.data_mut(|d| d.insert_temp(id, w));
    ui.add_enabled(ready && w != current, egui::Button::new("世界条件を適用")).clicked().then_some(WorldOp::SetWeather(w))
}

fn body_ui(ui: &mut Ui, id: Id, s: &WorldState, n: &Node, ready: bool) -> Option<WorldOp> {
    if let Some(record) = s.bodies.get(&n.id) {
        let first = record.first_hit_s.map_or_else(|| "なし".to_string(), |t| format!("{t:.4} 秒"));
        ui.label(format!("ベイク時の初回衝突　{first}　法線力積 {:.3} N·s", record.impulse_ns));
        ui.colored_label(MUTED, "後でキーや世界条件を変えても、記録した結果は再計算されません。");
    }
    if s.ground_normal().is_err() {
        ui.colored_label(WARN, "道路のない平地か一定斜面を選んでください。");
        return None;
    }
    if !n.keyframes.is_empty()
        || n.parent.is_some()
        || s.nodes.iter().any(|other| other.parent.as_ref() == Some(&n.id))
        || s.usage.get(&n.id).is_some_and(|u| u.role != Role::Solid)
    {
        ui.colored_label(WARN, "「接触する物体」で親子と既存のキーがない配置を使います。");
        return None;
    }
    let mut b = ui.data_mut(|d| d.get_temp::<Body>(id)).unwrap_or_else(|| Body {
        node_id: n.id.clone(),
        seconds: 2.,
        velocity_m_s: [0.; 3],
        mass_kg: 1.,
        drag_kg_s: 0.,
        friction: 0.45,
        restitution: 0.25,
        particles: 0,
        seed: 0,
        preset: Preset::Snow,
    });
    ui.label("姿勢を固定して 0 秒から計算し、1/240 秒ごとと衝突時にキーを作ります。");
    ui.horizontal_wrapped(|ui| {
        ui.label("時間");
        ui.add(DragValue::new(&mut b.seconds).speed(0.01).range(0.1..=10.).suffix(" 秒"));
        ui.label("質量");
        ui.add(DragValue::new(&mut b.mass_kg).speed(0.01).range(0.01..=10000.).suffix(" kg"));
        ui.label("空気抵抗");
        ui.add(DragValue::new(&mut b.drag_kg_s).speed(0.01).range(0.0..=100.).suffix(" kg/s"));
    });
    velocity(ui, "初速", &mut b.velocity_m_s, 100.);
    ui.horizontal_wrapped(|ui| {
        ui.label("摩擦係数");
        ui.add(DragValue::new(&mut b.friction).speed(0.01).range(0.0..=2.));
        ui.label("反発係数");
        ui.add(DragValue::new(&mut b.restitution).speed(0.01).range(0.0..=1.));
    });
    let w = s.weather;
    let [x, y, z] = w.wind_m_s;
    ui.colored_label(MUTED, format!("世界の重力 {:.2} m/s²　風 ({x:.1}, {y:.1}, {z:.1}) m/s", w.gravity_m_s2));
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.strong("初回衝突の飛散");
        for (kind, label) in [(Preset::Snow, "雪"), (Preset::Powder, "粉雪"), (Preset::Sand, "砂"), (Preset::Soil, "土")] {
            if ui.selectable_label(kind == b.preset && b.particles > 0, label).clicked() {
                b.preset = kind;
                if b.particles == 0 {
                    b.particles = 32;
                }
            }
        }
        ui.add(DragValue::new(&mut b.particles).range(0..=128).suffix(" 粒"));
        ui.label("乱数シード");
        ui.add(DragValue::new(&mut b.seed));
    });
    ui.colored_label(MUTED, "変形前の地面だけに衝突します。回転、ほかの物体との接触、地面の変形は含みません。");
    ui.data_mut(|d| d.insert_temp(id, b.clone()));
    ui.add_enabled(ready, egui::Button::new("落下と滑走をベイク")).clicked().then_some(WorldOp::SimulateBody(b))
}

fn usage_ui(ui: &mut Ui, id: Id, current: Usage, target: &str, ready: bool) -> Option<WorldOp> {
    let mut u = ui.data_mut(|d| d.get_temp::<Usage>(id)).unwrap_or(current);
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut u.role, Role::Solid, "接触する物体");
        ui.radio_value(&mut u.role, Role::Backdrop, "遠景");
        ui.radio_value(&mut u.role, Role::Foliage, "風で揺れる植生");
    });
    ui.colored_label(MUTED, "遠景と植生は接地検査の対象外です。植生は根元を原点にした独立配置に使います。");
    ui.checkbox(&mut u.partial, "未観測の部分がある");
    ui.checkbox(&mut u.baked_light, "光や影が色に焼き込まれている");
    ui.colored_label(MUTED, "観測範囲と光の情報は記録だけです。形や照明は変わりません。");
    ui.data_mut(|d| d.insert_temp(id, u));
    ui.add_enabled(ready && u != current, egui::Button::new("用途を適用")).clicked().then(|| WorldOp::SetUsage {
        node_id: target.into(),
        role: u.role,
        partial: u.partial,
        baked_light: u.baked_light,
    })
}

impl App {
    pub fn effects_window(&mut self, ctx: &egui::Context) {
        let Some(mut tab) = self.studio.effects else { return };
        if self.home || self.page.is_some() || self.stage == Stage::Modeling {
            return;
        }
        let mut open = true;
        egui::Window::new("物理と VFX").open(&mut open).collapsible(false).resizable(false).default_pos([320., 112.]).show(ctx, |ui| {
            ui.set_width(490.);
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut tab, EffectsTab::Contact, "接触と飛散");
                ui.selectable_value(&mut tab, EffectsTab::Body, "落下と滑走");
                ui.selectable_value(&mut tab, EffectsTab::Weather, "世界条件");
                ui.selectable_value(&mut tab, EffectsTab::Usage, "配置の用途");
            });
            ui.separator();
            let height = (ctx.content_rect().height() - 210.).clamp(120., 640.);
            egui::ScrollArea::vertical().id_salt(tab).max_height(height).min_scrolled_height(height).show(ui, |ui| {
                self.effects_body(ui, tab);
            });
        });
        self.studio.effects = open.then_some(tab);
    }

    fn effects_body(&mut self, ui: &mut Ui, tab: EffectsTab) {
        let (Some(l), Some(o)) = (&self.studio.loaded, &self.open) else { return };
        let s = &l.state;
        let ready = self.studio.can_print() && !self.production_pending;
        let id = ui.make_persistent_id((o.store.root(), &l.at.id, &l.at.head.sha256, l.at.generation, tab));
        ui.label(format!("{}　世代 {}", s.name, l.at.generation));
        if !ready {
            ui.colored_label(WARN, "再生と編集を止め、処理が終わると適用できます。");
        }
        ui.colored_label(MUTED, "世界条件・用途・落下・跡・粒の保存で形式 4 になります。取り消しは Ctrl+Z。");
        ui.separator();
        if tab == EffectsTab::Weather {
            if let Some(op) = weather_ui(ui, id, s.weather, ready) {
                self.world_ops("風・重力・降雪を変更", vec![op]);
            }
            return;
        }
        if tab == EffectsTab::Contact && !s.impacts.is_empty() {
            let clear = ui
                .horizontal_wrapped(|ui| {
                    ui.strong(format!("世界の接触記録　{} 件", s.impacts.len()));
                    ui.add_enabled(ready, egui::Button::new("跡と粒をすべて外す")).on_hover_text("拘束した位置のキーは残ります").clicked()
                })
                .inner;
            if clear {
                self.world_ops("世界の跡と粒を外す", vec![WorldOp::ClearImpacts {}]);
                return;
            }
            if let Some(warning) = s.mark_warning() {
                ui.colored_label(WARN, warning);
            }
            ui.collapsing("発生時刻と条件", |ui| {
                for b in &s.impacts {
                    let e = b.event;
                    let name = s.nodes.iter().find(|n| n.id == b.input.node_id).map_or("取り外し済み", |n| &n.name);
                    ui.label(format!(
                        "{:.3} 秒　{name}　{:.2} m/s　深さ {:.1} mm　{} 粒",
                        e.time_s,
                        e.speed_m_s,
                        e.depth_m * 1000.,
                        e.particles
                    ))
                    .on_hover_text(format!("{}　{} fps　シード {}", b.revision_id, b.input.fps, e.seed));
                }
            });
            ui.separator();
        }
        let node = match &self.studio.pick {
            Pick::Node(id) => s.nodes.iter().find(|n| n.revision.is_some() && n.id == *id),
            _ => None,
        };
        let Some(n) = node else {
            ui.label("世界に置いたモデルを選んでください。");
            return;
        };
        ui.strong(&n.name);
        if tab == EffectsTab::Body {
            if let Some(op) = body_ui(ui, id.with(&n.id), s, n, ready) {
                self.world_ops("落下と滑走をベイク", vec![op]);
            }
        } else if tab == EffectsTab::Usage {
            let current = s.usage.get(&n.id).copied().unwrap_or_default();
            if let Some(op) = usage_ui(ui, id.with(&n.id), current, &n.id, ready) {
                self.world_ops("配置の用途を変更", vec![op]);
            }
        } else {
            let target = n.id.clone();
            self.contact_controls(ui, &target, true);
        }
    }

    pub fn contact_ui(&mut self, ui: &mut Ui, n: &Node) {
        if n.revision.is_some() {
            ui.separator();
            self.contact_controls(ui, &n.id, false);
        }
    }

    fn contact_controls(&mut self, ui: &mut Ui, target: &str, expanded: bool) {
        let (Some(l), Some(o)) = (&self.studio.loaded, &self.open) else { return };
        let s = &l.state;
        let [start, end] = self.studio.span();
        let fps = self.studio.movie.fps;
        let trace = frame_count(start, end, fps).is_ok_and(|n| n <= 600);
        let ready = self.studio.can_print() && !self.production_pending && end > start;
        let id = Id::unique(("contact", o.store.root(), &l.at.id, target));
        let mut b = ui.data_mut(|d| d.get_temp::<BakeContact>(id)).unwrap_or_else(|| BakeContact {
            node_id: target.into(),
            start,
            end,
            fps,
            plane_y_m: 0.,
            slope_x: 0.,
            slope_z: 0.,
            pin: true,
            preset: Preset::Snow,
            radius_m: 0.14,
            depth_m: 0.,
            particles: 0,
            seed: 0,
            wind_m_s: [0.; 3],
        });
        (b.start, b.end, b.fps) = (start, end, fps);
        let solid = s.usage.get(target).is_none_or(|u| u.role == Role::Solid);
        if expanded {
            if !solid {
                ui.colored_label(WARN, "「配置の用途」で「接触する物体」を選んでください。");
                return;
            }
            ui.label(format!("動きの範囲　{start:.3} 〜 {end:.3} 秒　{fps} fps"));
            plane_ui(ui, s, &mut b);
        } else {
            ui.label(if b.slope_x == 0. && b.slope_z == 0. { "水平面 Y" } else { "斜面の原点 Y" });
            height(ui, &mut b);
        }
        let result = id.with((
            &l.at.head.sha256,
            l.at.generation,
            start.to_bits(),
            end.to_bits(),
            fps,
            b.plane_y_m.to_bits(),
            b.slope_x.to_bits(),
            b.slope_z.to_bits(),
        ));
        let check = ui
            .add_enabled(ready && solid, egui::Button::new(if expanded { "この面で検査" } else { "接地を検査" }))
            .on_hover_text(format!(
                "この部位を {start:.2}〜{end:.2} 秒、{fps} fps で検査。指定平面から法線方向に ±1 mm 以内を接触とします。"
            ))
            .on_disabled_hover_text("接触する物体を選び、範囲を指定し、再生と編集を止めてください")
            .clicked();
        if !expanded && ui.button("物理と VFX").clicked() {
            self.studio.effects = Some(EffectsTab::Contact);
        }
        if ready
            && let Some(report) = ui.data_mut(|d| d.get_temp::<Arc<ContactReport>>(result))
            && let Some(time) = show_report(ui, &report, expanded)
        {
            self.studio.time = time;
            self.studio.inspect_first_frame = time == 0.;
        }
        let apply = expanded && bake_ui(ui, s, &mut b, ready, trace);
        ui.data_mut(|d| d.insert_temp(id, b.clone()));
        if check {
            let c = Contact {
                world_id: l.at.id.clone(),
                base_generation: l.at.generation,
                node_id: target.into(),
                start,
                end,
                fps,
                plane_y_m: b.plane_y_m,
                slope_x: b.slope_x,
                slope_z: b.slope_z,
                trace,
            };
            let store = o.store.clone();
            self.production_pending = true;
            let ctx = ui.ctx().clone();
            ctx.data_mut(|d| d.remove::<Arc<ContactReport>>(result));
            self.background(ui.ctx(), move |k| {
                let answer = k
                    .world_contact(&store, &c)
                    .map(|r| {
                        ctx.data_mut(|d| d.insert_temp(result, Arc::new(r)));
                        None
                    })
                    .unwrap_or_else(|e| Some(Err(e)));
                Msg::Production(store.root().to_path_buf(), answer)
            });
        } else if apply {
            self.world_ops("接触をベイク", vec![WorldOp::BakeContact(b)]);
        }
    }
}

fn height(ui: &mut Ui, b: &mut BakeContact) {
    ui.add(DragValue::new(&mut b.plane_y_m).speed(0.01).suffix(" m").range(-10000.0..=10000.0));
}

fn plane_ui(ui: &mut Ui, s: &WorldState, b: &mut BakeContact) {
    ui.horizontal_wrapped(|ui| {
        ui.label("原点 Y");
        height(ui, b);
        for (v, axis) in [(&mut b.slope_x, "X 勾配 "), (&mut b.slope_z, "Z 勾配 ")] {
            ui.add(DragValue::new(v).speed(0.005).range(-2.0..=2.).prefix(axis).custom_formatter(|value, _| {
                if value.abs() < 0.0000005 {
                    "0.000".into()
                } else {
                    format!("{value:.6}").trim_end_matches('0').trim_end_matches('.').to_string()
                }
            }))
            .on_hover_text("1 m 進むと上がる高さ。0.25 は 25 %");
        }
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button("水平に戻す").clicked() {
            (b.slope_x, b.slope_z) = (0., 0.);
        }
        if let Ok(n) = s.ground_normal()
            && ui.button("地形に合わせる").clicked()
        {
            (b.plane_y_m, b.slope_x, b.slope_z) = (0., -n.x / n.y, -n.z / n.y);
        }
    });
}

fn show_report(ui: &mut Ui, r: &ContactReport, expanded: bool) -> Option<f32> {
    let mut jump = None;
    let first = r.first_contact_s.map_or_else(|| "なし".to_string(), |t| format!("{t:.3} 秒"));
    let mm = |v: f32| format!("{:.2} mm", if v.abs() < 0.000005 { 0. } else { v * 1000. });
    let drift = r.drift_m.map_or_else(|| "測定不可".to_string(), mm);
    ui.label(format!(
        "接触 {}/{}　初回 {first}　貫通 {}　最小のすき間 {}　滑り {drift}",
        r.contact_frames,
        r.frames,
        r.penetrating_frames,
        mm(r.min_gap_m)
    ))
    .on_hover_text(format!("{}　世代 {}　同じ頂点が連続して面に触れた間の最大変位です。", r.node_id, r.generation));
    if expanded && let Some(trace) = &r.trace {
        if let Some(gap) = trace.iter().filter_map(|f| f.surface_gap_y_m).min_by(f32::total_cmp) {
            ui.label(format!("変形後の地形までの最小鉛直差　{}", mm(gap)))
                .on_hover_text("各時刻の最下点から鉛直に測ります。指定面への法線距離とは異なります。");
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(f) = trace.iter().min_by(|a, b| a.gap_m.total_cmp(&b.gap_m))
                && ui.button(format!("最小のすき間へ　{:.3} 秒", f.time_s)).clicked()
            {
                jump = Some(f.time_s);
            }
            if let Some(t) = r.drift_at_s
                && ui.button(format!("最大の滑りへ　{t:.3} 秒")).clicked()
            {
                jump = Some(t);
            }
        });
    }
    jump
}

fn bake_ui(ui: &mut Ui, s: &WorldState, b: &mut BakeContact, ready: bool, trace: bool) -> bool {
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.strong("接触時の反応");
        if ui.button("拘束のみ").clicked() {
            (b.pin, b.depth_m, b.particles) = (true, 0., 0);
        }
        for (kind, label, depth, count) in [
            (Preset::Snow, "雪", 0.03, 48),
            (Preset::Powder, "粉雪", 0.03, 112),
            (Preset::Sand, "砂", 0.015, 64),
            (Preset::Soil, "土", 0.01, 16),
        ] {
            if ui.selectable_label(kind == b.preset && (b.depth_m > 0. || b.particles > 0), label).clicked() {
                (b.preset, b.depth_m, b.particles) = (kind, depth, count);
            }
        }
    });
    ui.checkbox(&mut b.pin, "支点を固定し、範囲内の動きを線形キーに置き換える");
    ui.horizontal_wrapped(|ui| {
        ui.label("半径");
        ui.add(DragValue::new(&mut b.radius_m).speed(0.005).range(0.02..=2.).suffix(" m"));
        ui.label("深さ");
        ui.add(DragValue::new(&mut b.depth_m).speed(0.001).range(0.0..=0.2).suffix(" m"));
        ui.label("飛散");
        ui.add(DragValue::new(&mut b.particles).range(0..=128).suffix(" 粒"));
    });
    if b.particles > 0 {
        velocity(ui, "追加の風", &mut b.wind_m_s, 30.);
        ui.horizontal(|ui| {
            ui.label("乱数シード");
            ui.add(DragValue::new(&mut b.seed));
            ui.colored_label(MUTED, "接近速度が 0 なら飛散しません。");
        });
    }
    let effects = b.depth_m > 0. || b.particles > 0;
    let why = if !trace {
        Some("動きの範囲を 1〜600 コマにしてください。")
    } else if !effects && !b.pin {
        Some("拘束、跡、飛散から選んでください。")
    } else if effects && s.ground_normal().is_err() {
        Some("跡と飛散には道路のない平地か一定斜面が必要です。")
    } else {
        None
    };
    if let Some(note) = why {
        ui.colored_label(WARN, note);
    } else if effects {
        ui.colored_label(MUTED, "地形に面を合わせてください。跡と粒は接触時に追加し、後から動きを変えても残ります。");
    }
    ui.add_enabled(ready && why.is_none(), egui::Button::new("接触をベイク")).clicked()
}
