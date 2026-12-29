//! 選択中の部位に回転のクリップを付ける。保存するまでは試算値だけを見る。
use crate::app::{App, MUTED, Msg, WARN};
use eframe::egui::{self, DragValue, RichText};
use kai_core::{
    model::Node,
    motion::{Clip, Motion},
    world::{WorldOp, WorldState},
};

impl App {
    pub fn contact_ui(&mut self, ui: &mut egui::Ui, n: &Node) {
        let (Some(loaded), Some(open)) = (self.studio.loaded.as_ref(), self.open.as_ref()) else { return };
        if n.revision.is_none() {
            return;
        }
        let [start, end] = self.studio.span();
        let fps = self.studio.movie.fps;
        let g = loaded.at.generation;
        let world = loaded.at.id.clone();
        let store = open.store.clone();
        let id = ui.make_persistent_id(("plane", store.root(), &world, &n.id));
        let mut plane = ui.data_mut(|d| d.get_temp::<f32>(id)).unwrap_or(0.);
        ui.separator();
        ui.label("水平面 Y");
        if ui.add(DragValue::new(&mut plane).speed(0.01).suffix(" m").range(-10000.0..=10000.0)).changed() {
            ui.data_mut(|d| d.insert_temp(id, plane));
        }
        let result = id.with((&loaded.at.head.sha256, g, start.to_bits(), end.to_bits(), fps, plane.to_bits()));
        let ready = self.studio.can_print() && !self.production_pending && end > start;
        if ui
            .add_enabled(ready, egui::Button::new("接地を検査"))
            .on_hover_text(format!(
                "この部位だけを {start:.2}〜{end:.2} 秒、{fps} fps で検査。水平面の上下 1 mm を接触とします。地形は含みません。"
            ))
            .on_disabled_hover_text("範囲を選び、編集と再生を止めてください")
            .clicked()
        {
            let c =
                kai_core::motion::Contact { world_id: world, base_generation: g, node_id: n.id.clone(), start, end, fps, plane_y_m: plane };
            self.production_pending = true;
            let ctx = ui.ctx().clone();
            ctx.data_mut(|d| d.remove::<String>(result));
            self.background(ui.ctx(), move |k| {
                let answer = k
                    .world_contact(&store, &c)
                    .map(|r| {
                        let first = r.first_contact_s.map_or_else(|| "なし".to_string(), |t| format!("{t:.3} 秒"));
                        let drift = r.drift_m.map_or_else(|| "測定不可".to_string(), |v| format!("{:.2} mm", v * 1000.));
                        let text = format!(
                            "接触 {}/{} コマ　初回 {first}　めり込み {} コマ　最小のすき間 {:.2} mm　水平変位 {drift}",
                            r.contact_frames,
                            r.frames,
                            r.penetrating_frames,
                            r.min_gap_m * 1000.
                        );
                        ctx.data_mut(|d| d.insert_temp(result, text));
                        None
                    })
                    .unwrap_or_else(|e| Some(Err(e)));
                Msg::Production(store.root().to_path_buf(), answer)
            });
        }
        if ready && let Some(text) = ui.data_mut(|d| d.get_temp::<String>(result)) {
            ui.label(text)
                .on_hover_text(format!("{}　世代 {g}　{fps} fps。水平変位は同じ頂点が連続して面に触れた間の最大値です。", n.name));
        }
    }

    pub fn motion_form(&mut self, ui: &mut egui::Ui, s: &WorldState, n: &Node) {
        let ready = self.studio.can_print();
        let time = self.studio.time;
        let generation = self.studio.loaded.as_ref().map(|l| l.at.generation);
        let id = ui.make_persistent_id(("motion_form", self.studio.id.as_ref(), generation, &n.id));
        let mut m = ui.data_mut(|d| d.get_temp::<Motion>(id)).unwrap_or_else(|| Motion {
            node_id: n.id.clone(),
            clip: Clip::Flap,
            start: time,
            seconds: 2.,
            cycles: Some(2),
            degrees: Some(32.),
            overlay: false,
            source_id: None,
        });
        m.start = time;
        ui.horizontal_wrapped(|ui| {
            ui.strong(&n.name);
            ui.label(format!("開始 {time:.2} 秒"));
            egui::ComboBox::from_id_salt("motion_style").selected_text(m.clip.name()).show_ui(ui, |ui| {
                for c in Clip::ALL {
                    if ui.selectable_value(&mut m.clip, c, c.name()).changed() {
                        m.source_id = None;
                        m.cycles = (c != Clip::Reuse).then_some(2);
                        m.degrees = (c != Clip::Reuse).then(|| c.default_degrees());
                    }
                }
            });
            ui.label("長さ");
            ui.add(DragValue::new(&mut m.seconds).speed(0.05).range(0.1..=3600.).suffix(" 秒"));
            if let (Some(count), Some(deg)) = (&mut m.cycles, &mut m.degrees) {
                ui.add(DragValue::new(count).range(1..=120).suffix(" 回"));
                ui.label(format!("{} 軸", m.clip.axis()));
                ui.add(DragValue::new(deg).range(-120.0..=120.0).suffix("°"))
                    .on_hover_text("負の角度で反対向きに回します。部位の原点が回転の中心です。");
            } else {
                let label = |node: &Node| format!("{}　{:.2} 秒", node.name, node.keyframes.last().unwrap().time - node.keyframes[0].time);
                let mut sources = s.nodes.iter().filter(|x| x.id != n.id && kai_core::motion::reusable(x));
                let current = sources.clone().find(|x| Some(&x.id) == m.source_id.as_ref()).map(label);
                egui::ComboBox::from_id_salt("source_motion").selected_text(current.unwrap_or_else(|| "転用元を選択".into())).show_ui(
                    ui,
                    |ui| {
                        if sources.clone().next().is_none() {
                            ui.label("回転が変わる別の部位が必要です");
                        }
                        for x in &mut sources {
                            ui.push_id(&x.id, |ui| {
                                if ui.selectable_value(&mut m.source_id, Some(x.id.clone()), label(x)).on_hover_text(&x.id).changed() {
                                    m.seconds = (x.keyframes.last().unwrap().time - x.keyframes[0].time).clamp(0.1, 3600.);
                                }
                            });
                        }
                    },
                );
                ui.label("同じ軸の部位から回転だけを移します");
            }
            if !n.keyframes.is_empty() {
                ui.checkbox(&mut m.overlay, "既存の動きに重ねる")
                    .on_hover_text("元のキーの位置と拡大率は保持します。前後の補間は変わる場合があります。");
            }
            match m.keys(s) {
                Ok(keys) => {
                    ui.label(RichText::new(format!("キー {} → {} 個", n.keyframes.len(), keys.len())).color(MUTED));
                    if ui
                        .add_enabled(ready, egui::Button::new("動きを追加"))
                        .on_disabled_hover_text("再生と編集が止まると追加できます")
                        .clicked()
                    {
                        self.world_ops(&format!("{}に{}を追加", n.name, m.clip.name()), vec![WorldOp::ApplyMotion(m.clone())]);
                    }
                }
                Err(e) => {
                    ui.label(RichText::new(e.message).color(WARN));
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(id, m));
    }
}

/// 密集するキーは目盛りだけ間引く。前後ボタンではすべてのキーに止まる。
pub fn key_strip(ui: &mut egui::Ui, keys: &[kai_core::geom::Keyframe], time: &mut f32, playing: &mut bool) -> Option<usize> {
    if keys.is_empty() {
        return None;
    }
    let mut cut = None;
    ui.horizontal(|ui| {
        let first = keys[0].time;
        let last = keys[keys.len() - 1].time;
        let pos = keys.partition_point(|k| k.time < *time);
        let current = keys.get(pos).filter(|k| k.time == *time).map(|_| pos);
        let text = if let Some(i) = current { format!("キー {} / {}", i + 1, keys.len()) } else { format!("キー {} 個", keys.len()) };
        ui.label(text);
        let (rect, r) = ui.allocate_exact_size(egui::vec2((ui.available_width() - 140.).max(60.), 22.), egui::Sense::click_and_drag());
        let span = (last - first).max(1e-6);
        let x = |t: f32| rect.left() + 6. + ((t - first) / span).clamp(0., 1.) * (rect.width() - 12.);
        let line = |x: f32, size: f32, stroke: egui::Stroke| {
            let mid = rect.center().y;
            ui.painter().line_segment([egui::pos2(x, mid - size), egui::pos2(x, mid + size)], stroke);
        };
        ui.painter().hline(rect.x_range(), rect.center().y, (1., MUTED));
        let mut prev = f32::NEG_INFINITY;
        for k in keys {
            let mark = x(k.time);
            if mark - prev > 2. {
                line(mark, 4., egui::Stroke::new(2., MUTED));
                prev = mark;
            }
        }
        if (first..=last).contains(time) {
            line(x(*time), 9., egui::Stroke::new(2., egui::Color32::WHITE));
        }
        if let Some(p) = r.hover_pos().or_else(|| r.interact_pointer_pos()) {
            let t = first + ((p.x - rect.left() - 6.) / (rect.width() - 12.)).clamp(0., 1.) * span;
            let right = keys.partition_point(|k| k.time < t).min(keys.len() - 1);
            let left = right.saturating_sub(1);
            let i = if (keys[right].time - t).abs() < (keys[left].time - t).abs() { right } else { left };
            let at = keys[i].time;
            line(x(at), 7., egui::Stroke::new(3., egui::Color32::LIGHT_BLUE));
            if r.clicked() || r.dragged() {
                *time = at;
                *playing = false;
            }
            r.on_hover_text(format!("キー {}　{at:.4} 秒　クリックかドラッグで移動", i + 1));
        }
        if ui
            .add_enabled(!*playing && current.is_some_and(|i| keys[i].time == *time), egui::Button::new("このキーを削除"))
            .on_disabled_hover_text("停止してキーを選択してください")
            .clicked()
        {
            cut = current;
        }
    });
    cut
}
