//! ホーム。作品を表紙と状態で並べ、始める・開く・戻る入口をまとめる (ADR 0020)。

use crate::app::{App, BAD, GOOD, MUTED, Msg, WARN};
use crate::commands::Cmd;
use eframe::egui::{self, Color32, RichText, Sense, vec2};
use kai_core::Store;
use kai_core::time::local;
use serde_json::Value;
use std::path::PathBuf;

const CARD: egui::Vec2 = vec2(232.0, 206.0);
const COVER: egui::Vec2 = vec2(232.0, 145.0);

impl App {
    pub fn go_home(&mut self, ctx: &egui::Context) {
        self.home = true;
        self.page = None;
        self.view.release();
        if let Some(o) = &mut self.open {
            o.playing = false;
        }
        self.studio.playing = false;
        self.read_works(ctx);
    }

    /// 一覧を読み、続けて表紙を 1 枚ずつ用意する。どちらも裏で行う。
    pub fn read_works(&mut self, ctx: &egui::Context) {
        self.round += 1;
        let (tx, again, prefs, round) = (self.tx.clone(), ctx.clone(), self.prefs.clone(), self.round);
        self.background(ctx, move |kai| {
            let list = kai.list_works(&prefs);
            let works = list.clone().unwrap_or_default();
            let _ = tx.send(Msg::Works(round, list));
            again.request_repaint();
            for w in works.iter().filter(|w| w["error"].is_null()) {
                let store = match w["path"].as_str() {
                    Some(p) => Store::open(&PathBuf::from(p)),
                    None => kai.open_project(w["project"].as_str().unwrap_or("")),
                };
                // 表紙が描けなくても、作品は開ける
                let png = store.and_then(|s| kai.work_cover(&s)).ok().flatten();
                let picture = png.and_then(|b| eframe::icon_data::from_png_bytes(&b).ok());
                if tx.send(Msg::Cover(w["id"].as_str().unwrap_or("").into(), picture)).is_err() {
                    break;
                }
                again.request_repaint();
            }
            Msg::Nothing
        });
    }

    pub fn start_sample(&mut self, ctx: &egui::Context) {
        if self.making {
            return;
        }
        self.making = true;
        self.background(ctx, |k| Msg::Opened(k.create_sample(&k.free_name("見本 雪の峠"))));
    }

    /// ホームで取り込むと、ファイルの名前で新しい作品を作って、その中に入れる。
    pub fn import_as_new(&mut self, ctx: &egui::Context, p: PathBuf) {
        let name = self.kai.free_name(&p.file_stem().unwrap_or_default().to_string_lossy());
        let made = self.kai.create_project(&name);
        let ok = made.is_ok();
        self.open_store(ctx, made);
        if ok {
            self.import(ctx, p);
        }
    }

    pub fn home_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(28, 20)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("界").size(34.0).strong());
                    ui.label(RichText::new("つくる、並べる、撮る。").color(MUTED).size(15.0));
                });
                ui.add_space(10.0);
                let mut go = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().button_padding = vec2(16.0, 10.0);
                    let main = egui::Button::new(RichText::new("新しい作品").size(15.0).color(Color32::WHITE))
                        .fill(Color32::from_rgb(38, 104, 122));
                    if ui.add(main).on_hover_text("空の作品を作る (Ctrl+N)").clicked() {
                        go = Some(Cmd::New);
                    }
                    for (c, name, tip) in [
                        (Cmd::Import, "取り込む", ".glb / .blend を複製して、新しい作品にする。窓にファイルを落としてもよい"),
                        (Cmd::OpenFolder, "フォルダを開く", "保存先の外にある作品を開く (Ctrl+O)"),
                        (Cmd::Sample, "見本から始める", "山小屋と雪の峠の入った作品を作る。Blender が無くても動く"),
                    ] {
                        if ui.button(RichText::new(name).size(15.0)).on_hover_text(tip).clicked() {
                            go = Some(c);
                        }
                    }
                    if self.making {
                        ui.spinner();
                        ui.label("見本を作っています…");
                    }
                });
                if let Some(c) = go {
                    self.run(&ctx, c);
                }
                self.works_ui(ui);
                self.takeover_ui(ui);
            });
        });
    }

    fn works_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.add_space(18.0);
        ui.label(RichText::new("最近の作品").size(16.0).strong());
        ui.add_space(4.0);
        let list = match self.works.clone() {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("作品を読んでいます…");
                });
                return;
            }
            Some(Err(e)) => {
                ui.add(egui::Label::new(RichText::new(e.message).color(WARN)).wrap());
                return;
            }
            Some(Ok(l)) => l,
        };
        if list.is_empty() {
            ui.label("まだ作品がありません。");
            ui.label(RichText::new("初めてなら「見本から始める」で、できあがった作品を触ってみるのが早道です。").color(MUTED));
            return;
        }
        let here = self.open.as_ref().map(|o| o.snap.project.id.clone());
        let mut pick = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(16.0, 16.0);
            for w in &list {
                if self.card(ui, w, here.is_some() && w["id"].as_str() == here.as_deref()) {
                    pick = Some(w.clone());
                }
            }
        });
        let Some(w) = pick else { return };
        if w["id"].as_str() == here.as_deref() {
            // 開いたままなので、選んだものや視点もそのまま続けられる
            self.home = false;
        } else if let Some(p) = w["path"].as_str() {
            self.open_folder(&ctx, p.into());
        } else {
            let r = self.kai.open_project(w["project"].as_str().unwrap_or(""));
            self.open_store(&ctx, r);
        }
    }

    fn card(&self, ui: &mut egui::Ui, w: &Value, here: bool) -> bool {
        let name = w["project"].as_str().unwrap_or("");
        let trouble = w["error"]["message"].as_str();
        let (rect, r) = ui.allocate_exact_size(CARD, if trouble.is_none() { Sense::click() } else { Sense::hover() });
        r.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, trouble.is_none(), name));
        if !ui.is_rect_visible(rect) {
            return r.clicked();
        }
        let p = ui.painter_at(rect.expand(2.0));
        p.rect_filled(rect, 8.0, Color32::from_rgb(40, 44, 50));
        let top = egui::Rect::from_min_size(rect.min, COVER);
        let round = egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
        match w["id"].as_str().and_then(|id| self.covers.get(id)) {
            Some(Some(t)) => {
                let all = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                p.add(egui::epaint::RectShape::filled(top, round, Color32::WHITE).with_texture(t.id(), all));
            }
            cover => {
                p.rect_filled(top, round, Color32::from_rgb(29, 32, 36));
                let text = if trouble.is_some() {
                    "開けません"
                } else if cover.is_some() {
                    "表紙はまだありません"
                } else {
                    ""
                };
                p.text(top.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(13.0), MUTED);
            }
        }
        let line = |y: f32, text: String, size: f32, color| {
            let mut job = egui::text::LayoutJob::simple_singleline(text, egui::FontId::proportional(size), color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(CARD.x - 24.0);
            p.galley(rect.min + vec2(12.0, COVER.y + y), ui.fonts_mut(|f| f.layout_job(job)), color);
        };
        line(9.0, name.into(), 15.0, Color32::from_rgb(230, 234, 238));
        match trouble {
            Some(t) => line(34.0, t.into(), 12.0, BAD),
            None => {
                let world = match w["worlds"].as_u64() {
                    Some(0) | None => "世界なし".into(),
                    Some(n) => format!("世界 {n}"),
                };
                let at = local(w["updated_at"].as_str().unwrap_or(""));
                line(34.0, format!("モデル {}・{world}　{at}", w["models"]), 12.0, MUTED);
            }
        }
        if here {
            let at = egui::Rect::from_min_size(top.min + vec2(8.0, 8.0), vec2(84.0, 22.0));
            p.rect_filled(at, 4.0, Color32::from_black_alpha(190));
            p.text(at.center(), egui::Align2::CENTER_CENTER, "開いています", egui::FontId::proportional(12.0), GOOD);
        }
        if r.hovered() || r.has_focus() {
            p.rect_stroke(rect, 8.0, (1.5, crate::app::ACCENT), egui::StrokeKind::Inside);
        }
        let r = match (trouble, w["path"].as_str()) {
            (Some(t), _) => r.on_hover_text(t),
            (None, Some(path)) => r.on_hover_text(kai_core::relocate::short(path.as_ref())),
            _ => r,
        };
        r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }
}
