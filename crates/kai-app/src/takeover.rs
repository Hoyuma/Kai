//! 前の置き場からの引き継ぎと、AI の接続の案内 (ADR 0018)。処理は kai-core に頼む。

use crate::app::{App, BAD, GOOD, MUTED, Msg, WARN};
use eframe::egui::{self, RichText};
use kai_core::relocate::{Carried, Outcome, short};
use kai_core::{Kai, KaiError};
use std::path::PathBuf;

pub enum News {
    /// 始めた作品
    Step(String),
    Done(Result<Vec<Carried>, KaiError>),
}

#[derive(Default)]
pub struct Takeover {
    /// 作品が残っている、前の置き場
    pub from: Option<PathBuf>,
    /// 一緒に入れた kai-cli
    pub cli: Option<PathBuf>,
    /// 動いている間の、今の作品
    now: Option<String>,
    pub result: Option<Result<Vec<Carried>, KaiError>>,
}

impl Takeover {
    pub fn new(kai: &Kai) -> Self {
        let cli = std::env::current_exe().ok().map(|p| p.with_file_name("kai-cli.exe")).filter(|p| p.is_file());
        Self { from: kai.takeover_source(), cli, ..Default::default() }
    }
}

impl App {
    pub fn takeover_news(&mut self, n: News) {
        match n {
            News::Step(name) => self.takeover.now = Some(name),
            News::Done(r) => {
                self.takeover.now = None;
                self.takeover.result = Some(r);
                if self.show_open.is_some() {
                    self.show_open = Some(self.kai.list_projects().unwrap_or_default());
                }
            }
        }
    }

    fn take_over(&mut self, ctx: &egui::Context, copy: bool) {
        let Some(from) = self.takeover.from.clone() else { return };
        self.takeover.now = Some(String::new());
        self.takeover.result = None;
        let (tx, again) = (self.tx.clone(), ctx.clone());
        self.background(ctx, move |kai| {
            let step = |what: &str, p: &std::path::Path| {
                if what == "project" {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let _ = tx.send(Msg::Takeover(News::Step(name)));
                    again.request_repaint();
                }
                Ok(())
            };
            Msg::Takeover(News::Done(kai.take_over(&from, copy, &step)))
        });
    }

    /// 「開く」の窓の中に出す。前の置き場に作品が無ければ、何も出さない。
    pub fn takeover_ui(&mut self, ui: &mut egui::Ui) {
        let Some(from) = self.takeover.from.clone() else { return };
        ui.separator();
        ui.label(format!("前の置き場に作品があります: {}", short(&from)));
        ui.label(RichText::new("複製して、全ファイルを照合してから開けるようにします。元の作品は変えません。").color(MUTED));
        if let Some(name) = &self.takeover.now {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("確かめています: {name}"));
            });
            return;
        }
        let (mut copy, mut check) = (false, false);
        ui.horizontal(|ui| {
            copy = ui.button("引き継ぐ").clicked();
            check = ui.button("元と照合する").on_hover_text("写さずに、引き継いだ後に元が変わったかを調べる").clicked();
        });
        if copy || check {
            self.take_over(&ui.ctx().clone(), copy);
        }
        match &self.takeover.result {
            Some(Ok(list)) => {
                for c in list {
                    let (text, color) = describe(c);
                    ui.label(RichText::new(text).color(color).size(12.0)).on_hover_text(c.changes.join("\n"));
                }
            }
            Some(Err(e)) => {
                ui.colored_label(BAD, &e.message);
            }
            None => {}
        }
    }

    /// 界の版・保存先と、AI アプリに貼る設定。ファイルは書き換えない。
    pub fn connect_info(&mut self, ui: &mut egui::Ui) {
        ui.label(format!("界の版: {}", kai_core::version()));
        match self.takeover.cli.clone() {
            Some(exe) => {
                ui.horizontal(|ui| {
                    for (client, label, place) in [
                        ("claude", "Claude Code の設定をコピー", "作業フォルダの .mcp.json の kai を、これに置き換えます"),
                        ("codex", "Codex の設定をコピー", "<ユーザー>\\.codex\\config.toml の [mcp_servers.kai] を、これに置き換えます"),
                    ] {
                        if ui.button(label).on_hover_text(place).clicked() {
                            match kai_core::connect::config(client, &exe, &self.kai.workspace) {
                                Ok(text) => {
                                    ui.ctx().copy_text(text);
                                    self.say(format!("コピーしました。{place}。その後、AI アプリを開き直してください"), GOOD);
                                }
                                Err(e) => self.say(e.message, BAD),
                            }
                        }
                    }
                });
                ui.label(
                    RichText::new(format!("AI の接続先: {}。界は AI アプリの設定ファイルを書き換えません。", short(&exe))).color(MUTED),
                );
            }
            None => {
                ui.colored_label(WARN, "kai.exe と同じフォルダに kai-cli.exe がないため、AI の接続設定を出せません");
            }
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("AI が見られるのは、この保存先だけです: {}", short(&self.kai.workspace))).color(MUTED));
            if ui.button("保存先を開く").clicked()
                && let Err(e) = self.kai.show_workspace()
            {
                self.say(e.message, BAD);
            }
        });
    }
}

fn describe(c: &Carried) -> (String, egui::Color32) {
    let size = format!("{} ファイル、{:.1} MB", c.files, c.bytes as f64 / 1e6);
    let n = &c.project;
    match (c.outcome, &c.contents) {
        (Outcome::Copied, Some(k)) => {
            (format!("{n}: 引き継ぎました。全ファイル一致 ({size})。版 {}、リビジョン {}、世界 {}", k.scenes, k.revisions, k.worlds), GOOD)
        }
        (Outcome::Unchanged, _) => (format!("{n}: 引き継ぎ済み。元はそのときのままです ({size})"), GOOD),
        (Outcome::Changed, _) => (format!("{n}: 引き継いだ後に、元が {} か所変わっています", c.changes.len()), WARN),
        (Outcome::Failed, _) => (format!("{n}: {}", c.error.as_ref().map_or("引き継げませんでした", |e| e.message.as_str())), BAD),
        _ => (format!("{n}: まだ引き継いでいません ({size})"), MUTED),
    }
}
