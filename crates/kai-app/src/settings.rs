//! 設定。界の全体に効くものだけを 1 か所に集める (ADR 0020)。作品の中身は変えない。

use crate::app::{ACCENT, App, BAD, GOOD, MUTED, Msg, WARN};
use crate::commands::{LIST, MENUS};
use crate::panels::section;
use eframe::egui::{self, RichText};
use kai_core::relocate::short;
use kai_core::world::Quality;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    General,
    Gpu,
    Engines,
    Ai,
    Place,
    Phone,
    Keys,
    Diagnose,
}

const PAGES: [(Page, &str); 8] = [
    (Page::General, "一般"),
    (Page::Gpu, "描画と GPU"),
    (Page::Engines, "エンジン"),
    (Page::Ai, "AI 接続"),
    (Page::Place, "保存先"),
    (Page::Phone, "スマホと端末"),
    (Page::Keys, "ショートカット"),
    (Page::Diagnose, "診断"),
];

pub const QUALITIES: [(Quality, &str); 3] = [(Quality::Draft, "下書き"), (Quality::Standard, "標準"), (Quality::High, "高品質")];

impl App {
    pub fn keep_prefs(&mut self) {
        if let Err(e) = self.kai.save_settings(&self.prefs) {
            self.say(format!("設定を保存できませんでした: {}", e.message), BAD);
        }
    }

    pub fn settings_ui(&mut self, ui: &mut egui::Ui, page: Page) {
        let mut next = Some(page);
        egui::Panel::left("settings").resizable(false).exact_size(170.0).show(ui, |ui| {
            ui.add_space(12.0);
            ui.label(RichText::new("設定").size(19.0).strong());
            ui.label(RichText::new("界の全体に効きます").color(MUTED).size(12.0));
            ui.add_space(8.0);
            for (p, name) in PAGES {
                let b = egui::Button::selectable(p == page, name).min_size(egui::vec2(ui.available_width(), 28.0));
                if ui.add(b).clicked() {
                    next = Some(p);
                }
            }
            ui.add_space(12.0);
            if ui.button("設定を閉じる").on_hover_text("Esc").clicked()
                || (self.palette.is_none() && ui.input(|i| i.key_pressed(egui::Key::Escape)))
            {
                next = None;
            }
        });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt(PAGES.iter().position(|p| p.0 == page)).auto_shrink(false).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 8)).show(ui, |ui| {
                    ui.set_max_width(720.0);
                    ui.label(RichText::new(PAGES.iter().find(|p| p.0 == page).expect("page").1).size(19.0).strong());
                    match page {
                        Page::General => self.general_ui(ui),
                        Page::Gpu => self.gpu_ui(ui),
                        Page::Engines => self.engines_ui(ui),
                        Page::Ai => self.connect_info(ui),
                        Page::Place => self.place_ui(ui),
                        Page::Phone => self.phone_ui(ui),
                        Page::Keys => keys_ui(ui),
                        Page::Diagnose => self.diagnose_ui(ui),
                    }
                });
            });
        });
        self.page = next;
    }

    fn general_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "文字と部品の大きさ");
        ui.horizontal_wrapped(|ui| {
            for s in [0.9f32, 1.0, 1.1, 1.25, 1.5] {
                if ui.add(egui::Button::selectable((self.prefs.scale - s).abs() < 0.01, format!("{:.0} %", s * 100.0))).clicked() {
                    ui.ctx().set_zoom_factor(s);
                }
            }
        });
        ui.label(RichText::new("Ctrl と + / - でも変えられます。次に開いたときも同じ大きさです。").color(MUTED).size(12.0));
        section(ui, "界について");
        ui.label(format!("界 {}", kai_core::version()));
        ui.label(RichText::new("自分で世界を作り込むための、3D の制作と研究の道具です。").color(MUTED));
    }

    fn gpu_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "使っている GPU");
        ui.label(&self.view.gpu);
        section(ui, "世界の描画の品質");
        ui.horizontal(|ui| self.quality_ui(ui));
        ui.label(
            RichText::new("影の細かさと、物の隙間の暗がり (AO) が変わります。静止画の品質は撮影の画面で選びます。").color(MUTED).size(12.0),
        );
        section(ui, "造形の表示");
        if ui.checkbox(&mut self.view.grid, "グリッドを出す").changed() {
            self.prefs.grid = self.view.grid;
            self.keep_prefs();
        }
    }

    pub fn quality_ui(&mut self, ui: &mut egui::Ui) {
        for (q, name) in QUALITIES {
            if ui
                .selectable_value(&mut self.studio.quality, q, name)
                .on_hover_text("影の細かさと、物の隙間の暗がり (AO) だけが変わる")
                .changed()
            {
                self.prefs.quality = q;
                self.keep_prefs();
            }
        }
    }

    fn engines_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("界のエンジンだけでも、造形・世界・撮影ができます。ほかは、あれば使います。").color(MUTED));
        ui.add_space(8.0);
        for e in self.engines.as_array().into_iter().flatten() {
            ui.horizontal_wrapped(|ui| {
                let (text, color) = match e["status"].as_str() {
                    Some("available") => ("使えます", GOOD),
                    Some("unavailable") => ("見つかりません", BAD),
                    _ => ("未実装", MUTED),
                };
                ui.strong(e["name"].as_str().unwrap_or(""));
                if let Some(v) = e["version"].as_str() {
                    ui.label(v);
                }
                ui.label(RichText::new(text).color(color));
            });
            if let Some(why) = e["reason"].as_str() {
                ui.add(egui::Label::new(RichText::new(why).color(MUTED).size(12.0)).wrap());
            }
            ui.add_space(6.0);
        }
        section(ui, "空力の比較");
        ui.label(RichText::new("いまは AI と CLI からだけ頼めます。画面からはまだ頼めません。結果は「処理」に並びます。").color(MUTED));
        ui.add_space(6.0);
        if self.engines.is_null() {
            ui.spinner();
        }
        if ui.button("エンジンを探し直す").clicked() {
            self.engines = serde_json::Value::Null;
            self.background(ui.ctx(), |k| Msg::Engines(k.engines()));
        }
    }

    fn place_ui(&mut self, ui: &mut egui::Ui) {
        section(ui, "作品の保存先");
        ui.add(egui::Label::new(short(&self.kai.workspace)).wrap());
        if let Some(e) = self.kai.workspace_problem() {
            ui.add(egui::Label::new(RichText::new(e.message).color(WARN)).wrap());
        }
        if ui.button("保存先を開く").clicked()
            && let Err(e) = self.kai.show_workspace()
        {
            self.say(e.message, BAD);
        }
        ui.label(
            RichText::new("作品はいつも自動で保存されます。場所を変えるには、環境変数 KAI_WORKSPACE か --workspace を使います。")
                .color(MUTED)
                .size(12.0),
        );
        if !self.prefs.recent.is_empty() {
            section(ui, "保存先の外で開いた作品");
            let mut forget = None;
            for (i, p) in self.prefs.recent.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(short(p));
                    if ui.small_button("一覧から外す").on_hover_text("ホームに出なくなるだけで、作品は消えません").clicked()
                    {
                        forget = Some(i);
                    }
                });
            }
            if let Some(i) = forget {
                self.prefs.recent.remove(i);
                self.keep_prefs();
            }
        }
        self.takeover_ui(ui);
    }

    fn diagnose_ui(&mut self, ui: &mut egui::Ui) {
        let s = self.view.stats();
        let mut rows = vec![
            ("界の版", kai_core::version().to_string()),
            ("GPU", self.view.gpu.clone()),
            ("界の RAM", self.memory.1.map_or("分かりません".into(), |m| format!("{} MB", m / 1024 / 1024))),
            ("形状の GPU メモリ", format!("{:.1} MB", s.geometry_bytes as f64 / 1048576.0)),
            ("最後に描いた三角形 / 描画", format!("{} / {}", s.triangles, s.draws)),
            ("描画の準備 (CPU)", format!("{:.1} ms", self.view.cpu_ms)),
            ("保存先", short(&self.kai.workspace)),
        ];
        for e in self.engines.as_array().into_iter().flatten() {
            let state = e["version"].as_str().or(e["reason"].as_str()).unwrap_or("").to_string();
            rows.push((e["name"].as_str().unwrap_or(""), state));
        }
        ui.add_space(8.0);
        egui::Grid::new("diagnose").num_columns(2).spacing([20.0, 6.0]).show(ui, |ui| {
            for (k, v) in &rows {
                ui.label(RichText::new(*k).color(MUTED));
                ui.add(egui::Label::new(v).wrap());
                ui.end_row();
            }
        });
        ui.add_space(8.0);
        if ui.button("診断をコピー").on_hover_text("不具合を伝えるとき用。作品の名前や中身は入りません").clicked()
        {
            ui.ctx().copy_text(rows.iter().map(|(k, v)| format!("{k}: {v}\n")).collect());
            self.say("診断をコピーしました", GOOD);
        }
    }
}

fn keys_ui(ui: &mut egui::Ui) {
    section(ui, "3D ビュー");
    let row = |ui: &mut egui::Ui, a: &str, b: &str| {
        ui.label(RichText::new(a).color(ACCENT));
        ui.label(b);
        ui.end_row();
    };
    egui::Grid::new("mouse").num_columns(2).min_col_width(150.0).spacing([20.0, 5.0]).show(ui, |ui| {
        for (a, b) in MOUSE {
            row(ui, a, b);
        }
    });
    for (menu, name) in MENUS {
        section(ui, name);
        egui::Grid::new(name).num_columns(2).min_col_width(150.0).spacing([20.0, 5.0]).show(ui, |ui| {
            for e in LIST.iter().filter(|e| e.menu == menu && e.keys.is_some()) {
                row(ui, &e.key_text(), e.name);
            }
        });
    }
}

pub const MOUSE: [(&str, &str); 7] = [
    ("左ドラッグ", "回る"),
    ("右・中ドラッグ", "平行に動く"),
    ("ホイール", "近づく・離れる"),
    ("クリック", "選ぶ"),
    ("右クリック", "その場所でできる操作を開く"),
    ("移動の道具で左ドラッグ", "掴んだものを水平に動かす"),
    ("移動の道具で Shift+ドラッグ", "上下に動かす"),
];
