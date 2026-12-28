//! 造形・世界・撮影から同じ手順で開く選択メニューと下欄 (ADR 0031)。

use crate::app::{ACCENT, App, BAD, MUTED, WARN, origin_name};
use crate::commands::{Cmd, entry};
use crate::panels::status;
use crate::world::{Pick, Stage};
use eframe::egui::{self, RichText};
use kai_core::history::{Entry, History};
use kai_core::model::{Node, Revision};
use kai_core::{KaiError, Result};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// 作品を閉じると受信口ごと捨てる。別の世界・世代から遅れて届いた答えは表示しない。
pub struct Panel {
    world: Option<String>,
    generation: u64,
    seq: u64,
    rx: Receiver<Result<History>>,
    answer: Option<Result<History>>,
}

impl App {
    fn selected_model(&self) -> Option<&Node> {
        if self.stage == Stage::Modeling {
            self.open.as_ref()?.node()
        } else {
            let Pick::Node(id) = &self.studio.pick else { return None };
            self.studio.state()?.nodes.iter().find(|n| n.id == *id)
        }
    }

    pub fn measured(&self) -> Option<(&str, &Revision)> {
        let o = self.open.as_ref()?;
        let n = self.selected_model()?;
        let r = if self.stage == Stage::Modeling {
            match &o.compare {
                Some((a, _, _)) => o.revision(a)?,
                None => o.current(n)?,
            }
        } else {
            self.studio.loaded.as_ref()?.pinned.get(n.revision.as_deref()?)?
        };
        Some((&n.name, r))
    }

    /// 右ドラッグは従来通り平行移動。クリックだけを拾い、選択と世代に結び付ける。
    pub fn selection_menu(&mut self, response: &egui::Response) {
        let Some(o) = &self.open else { return };
        let modeling = self.stage == Stage::Modeling;
        let key = if modeling {
            (None, o.snap.project.generation)
        } else {
            let Some(l) = &self.studio.loaded else { return };
            (Some(&l.at.id), l.at.generation)
        };
        let node = self.selected_model();
        let id = response.id.with((&o.snap.project.id, key, node.map(|n| &n.id), self.stage as u8));
        let selected = node.is_some();
        egui::Popup::context_menu(response).id(id).show(|ui| {
            ui.set_min_width(218.0);
            let name = self.selected_model().map_or(if modeling { "造形" } else { "世界" }, |n| &n.name);
            ui.add(egui::Label::new(RichText::new(name).color(ACCENT).strong()).truncate());
            ui.separator();
            if selected {
                self.entry_button(ui, entry(Cmd::Measure));
                if modeling {
                    self.entry_button(ui, entry(Cmd::Views));
                }
                self.entry_button(ui, entry(Cmd::MoveTool));
            }
            self.entry_button(ui, entry(Cmd::Fit));
            if modeling {
                self.entry_button(ui, entry(Cmd::Wire));
            }
            ui.separator();
            self.entry_button(ui, entry(Cmd::History));
            self.entry_button(ui, entry(Cmd::Undo));
            self.entry_button(ui, entry(Cmd::Redo));
            if selected {
                ui.separator();
                self.entry_button(ui, entry(Cmd::Remove));
            }
        });
    }

    pub fn measure_panel(&self, ui: &mut egui::Ui) {
        let Some((name, r)) = self.measured() else {
            let text = if self.selected_model().is_some() {
                "このモデルの版の計測値をまだ取得できていません。"
            } else {
                "3D ビューか左の一覧で、計測したいモデルを選んでください。"
            };
            ui.label(RichText::new(text).color(MUTED));
            return;
        };
        let m = &r.measurement;
        let kind = if self.stage != Stage::Modeling {
            "世界に固定"
        } else if self.open.as_ref().is_some_and(|o| o.compare.is_some()) {
            "比較の基準"
        } else {
            "造形"
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("{name}　r{}（{kind}）", r.number));
            let (text, color) = status(r.status);
            ui.colored_label(color, text);
            ui.colored_label(MUTED, "配置・拡大縮小前のモデルの値");
        });
        ui.horizontal_wrapped(|ui| {
            let size = m.size;
            let volume = m.volume.map_or_else(|| "開いた形のため算出せず".into(), |v| format!("{v:.4} m³"));
            for (label, text) in [
                ("寸法 X × Y × Z", format!("{:.4} × {:.4} × {:.4} m", size[0], size[1], size[2])),
                ("表面積", format!("{:.4} m²", m.area)),
                ("体積", volume),
                ("部品", m.parts.to_string()),
                ("三角形", m.triangles.to_string()),
                ("開いた辺", m.open_edges.to_string()),
            ] {
                ui.vertical(|ui| {
                    ui.label(RichText::new(label).color(MUTED).size(12.5));
                    ui.label(RichText::new(text).size(15.0));
                });
                ui.add_space(12.0);
            }
        });
        if m.parts > 1 {
            ui.colored_label(WARN, "部品ごとの合計です。重なりは差し引いていません。");
        }
        for w in &r.warnings {
            ui.colored_label(WARN, w);
        }
        ui.collapsing(format!("検証の内訳（{} 項目）", r.checks.len()), |ui| {
            for c in &r.checks {
                let (mark, col) = status(c.status);
                ui.colored_label(col, format!("{mark}　{}　{}", c.title, c.detail));
            }
        });
    }

    pub fn history_panel(&mut self, ui: &mut egui::Ui) {
        let Some(o) = &mut self.open else { return };
        let (world, name, generation, seq) = if self.stage == Stage::Modeling {
            (None, "造形".to_owned(), o.snap.project.generation, o.snap.state.seq)
        } else {
            let Some(l) = &self.studio.loaded else {
                ui.label("世界を開くと、その世界の操作履歴が表示されます。");
                return;
            };
            (Some(l.at.id.clone()), format!("世界　{}", l.state.name), l.at.generation, l.state.seq)
        };
        if o.history.as_ref().is_none_or(|p| p.world != world || p.generation != generation || p.seq != seq) {
            let (tx, rx) = channel();
            let (store, kai, ctx) = (o.store.clone(), self.kai.clone(), ui.ctx().clone());
            o.history = Some(Panel { world: world.clone(), generation, seq, rx, answer: None });
            std::thread::spawn(move || {
                let _ = tx.send(kai.edit_history(&store, world.as_deref()));
                ctx.request_repaint();
            });
        }
        let p = o.history.as_mut().expect("履歴の受信口");
        if p.answer.is_none() {
            p.answer = match p.rx.try_recv() {
                Ok(a) => Some(a),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(KaiError::new("interrupted", "履歴の読み込みが中断されました"))),
            };
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("{name} の操作履歴"));
            ui.colored_label(MUTED, format!("世代 {generation}　上の「元に戻す」「やり直す」で 1 手ずつ移動"));
        });
        match &p.answer {
            None => {
                ui.spinner();
            }
            Some(Ok(h)) if h.generation == generation && h.current.seq == seq => {
                for w in &h.warnings {
                    ui.colored_label(WARN, w);
                }
                egui::Grid::new("history").num_columns(4).spacing([22.0, 5.0]).show(ui, |ui| {
                    history_row(ui, "現在", &h.current, ACCENT);
                    for (i, e) in h.past.iter().enumerate() {
                        history_row(ui, &format!("{} 手前", i + 1), e, ui.visuals().text_color());
                    }
                    for (i, e) in h.redo.iter().enumerate() {
                        history_row(ui, &format!("やり直し {}", i + 1), e, MUTED);
                    }
                });
                if h.more_past || h.more_redo {
                    ui.colored_label(MUTED, "現在の版に近い過去 15 件と、やり直し 16 件までを表示しています。");
                }
            }
            Some(result) => {
                ui.colored_label(BAD, result.as_ref().err().map_or("表示中の世代と違います。更新をお待ちください。", |e| &e.message));
                if ui.button("履歴を読み直す").clicked() {
                    o.history = None;
                }
            }
        }
    }
}

fn history_row(ui: &mut egui::Ui, step: &str, e: &Entry, color: egui::Color32) {
    ui.colored_label(color, step);
    ui.colored_label(MUTED, kai_core::time::local(&e.created_at));
    ui.colored_label(MUTED, origin_name(&e.origin));
    let label = if e.label.is_empty() { "操作名なし" } else { &e.label };
    ui.colored_label(color, label);
    ui.end_row();
}
