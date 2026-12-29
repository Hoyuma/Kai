//! スマホへの受け渡しの窓 (ADR 0010)。宛先・許可・端末を変えられるのは、この画面だけ。通信は裏で行う。

use crate::app::{ACCENT, App, BAD, GOOD, MUTED, Msg, WARN};
use eframe::egui::{self, RichText};
use kai_core::time::local;
use kai_core::{Kai, KaiError, Store};
use serde_json::Value;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 返事と依頼を確かめる間隔
const EVERY: Duration = Duration::from_secs(30);
/// 依頼を描いている間の間隔。できた絵と取り消しを、早く伝える
const SOON: Duration = Duration::from_secs(5);

pub enum News {
    Settings(Result<Value, KaiError>),
    State(Result<Value, KaiError>),
    Code(Result<String, KaiError>),
    Shared(Result<Value, KaiError>),
    /// 送ったものの名前と、送った後の一覧
    Shelved(Result<(String, Value), KaiError>),
    Replies(Value),
    /// 依頼の進み方と、その後の一覧 (読めたときだけ)
    Asks(Value, Option<Value>),
}

#[derive(Default)]
pub struct Phone {
    /// 宛先が設定されているか
    pub on: bool,
    pub busy: bool,
    /// 世界を描いて送っている
    pub showing: bool,
    show: bool,
    url: String,
    settings: Value,
    state: Value,
    code: Option<(String, Instant)>,
    trouble: String,
    /// いま開いている作品。返事を待つ裏の処理と共有する
    pub opened: Arc<Mutex<Option<Store>>>,
    /// もう一度押すと外す・消すもの
    sure: Option<String>,
}

/// 界を開いている間、設定してあれば返事を取りに行く。つながらない間は黙って次を待つ。
/// 開いている作品が保存先の外にあっても届くよう、それも探す。
pub fn watch(kai: &Kai, tx: &Sender<Msg>, ctx: &egui::Context, opened: Arc<Mutex<Option<Store>>>) {
    let (kai, tx, ctx) = (kai.clone(), tx.clone(), ctx.clone());
    std::thread::spawn(move || {
        let first = kai.relay_settings();
        if matches!(&first, Err(e) if e.code == "unsupported") || tx.send(Msg::Phone(News::Settings(first))).is_err() {
            return;
        }
        let mut replies = Instant::now();
        loop {
            // 通信の間は鍵を放しておく。持ったままだと、画面が作品を開くのを待たせる
            let stores: Vec<Store> = opened.lock().unwrap().iter().cloned().collect();
            let on = kai.relay_settings().is_ok_and(|s| s["configured"] == true);
            // 描いている間も、返事を取りに行くのは 30 秒ごと
            let due = replies <= Instant::now();
            if due {
                replies = Instant::now() + EVERY;
            }
            if on
                && due
                && let Ok(v) = kai.receive_replies(&stores)
                && v["received"].as_array().is_some_and(|a| !a.is_empty())
            {
                if tx.send(Msg::Phone(News::Replies(v))).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            // 古い預かり先や、つながらない間は、黙って次を待つ
            let asks = if on { kai.serve_asks(&stores).unwrap_or_default() } else { Value::Null };
            if asks["news"].as_array().is_some_and(|a| !a.is_empty()) {
                if tx.send(Msg::Phone(News::Asks(asks["news"].clone(), kai.relay_state().ok()))).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            std::thread::sleep(if asks["active"] == true { SOON } else { EVERY });
        }
    });
}

impl App {
    fn phone_task(&mut self, ctx: &egui::Context, f: impl FnOnce(&Kai) -> News + Send + 'static) {
        self.phone.busy = true;
        self.phone.trouble.clear();
        self.background(ctx, |k| Msg::Phone(f(k)));
    }

    pub fn open_phone(&mut self, ctx: &egui::Context) {
        self.phone.show = true;
        self.phone.sure = None;
        self.phone_task(ctx, |k| News::Settings(k.relay_settings()));
    }

    pub fn share(&mut self, ctx: &egui::Context, job: String) {
        let Some(store) = self.open.as_ref().map(|o| o.store.clone()) else { return };
        self.phone.show = true;
        // 取り消した後でもう一度送れるよう、押すたびに新しい依頼にする
        let request = kai_core::store::new_id("req");
        self.phone_task(ctx, move |k| News::Shared(k.share_review(&store, &job, kai_core::tools::week(), Some(&request))));
    }

    /// 決定版の書き出しを棚へ送り、棚の一覧を読み直す。
    pub fn shelve(&mut self, ctx: &egui::Context, job: String) {
        let Some(store) = self.open.as_ref().map(|o| o.store.clone()) else { return };
        self.phone.show = true;
        let request = kai_core::store::new_id("req");
        self.phone_task(ctx, move |k| {
            News::Shelved(
                k.send_to_shelf(&store, &job, Some(&request))
                    .and_then(|v| Ok((v["title"].as_str().unwrap_or("決定版").to_string(), k.relay_state()?))),
            )
        });
    }

    /// 窓の上に、選んでいるモデルを送る手順を出す。
    fn send_ui(&mut self, ui: &mut egui::Ui) {
        if !self.home
            && self.stage != crate::world::Stage::Modeling
            && let Some(name) = self.studio.state().map(|s| s.name.clone())
        {
            ui.strong(format!("世界「{name}」を出す"));
            self.window_ui(ui);
            ui.separator();
            return;
        }
        let picked = self.open.as_ref().filter(|_| !self.home && self.stage == crate::world::Stage::Modeling);
        match picked.and_then(|o| Some((o.node()?.name.clone(), o.current(o.node()?)?.clone()))) {
            Some((name, r)) => {
                ui.strong(format!("{name} を送る"));
                self.final_ui(ui, &r);
            }
            None => {
                ui.label(RichText::new("「造形」でモデルを選ぶか、「世界」で世界を開くと、ここから送れます。").color(MUTED));
            }
        }
        ui.separator();
    }

    /// 棚に置いてある、このモデルの版の番号。一覧を読んでいなければ分からない。
    pub fn on_shelf(&self, asset: &str) -> Option<u64> {
        let item = kai_core::relay::shelf_item(&self.open.as_ref()?.snap.project.id, asset);
        self.phone.state["shelf"].as_array()?.iter().find(|x| x["item"] == item.as_str())?["about"]["number"].as_u64()
    }

    /// 棚にある版が、いま開いている作品の決定版と違うときの知らせ。
    /// 画面で見ている世界を描いて窓に出し、棚の一覧を読み直す。
    pub fn show_world(&mut self, ctx: &egui::Context) {
        let Some(store) = self.open.as_ref().map(|o| o.store.clone()) else { return };
        let Some(seen) = self.studio.loaded.as_ref().map(|l| l.at.clone()) else { return };
        if self.studio.id.as_ref() != Some(&seen.id) {
            return;
        }
        let request = kai_core::store::new_id("req");
        self.phone.showing = true;
        self.phone_task(ctx, move |k| {
            News::Shelved(k.send_world(&store, &seen, Some(&request)).and_then(|v| {
                let name = v["title"].as_str().unwrap_or("世界");
                let title = match v["left_out"].as_u64() {
                    Some(n) if n > 0 => format!("「{name}」(場所は 8 か所まで。{n} か所は入れていません)"),
                    _ => format!("「{name}」"),
                };
                Ok((title, k.relay_state()?))
            }))
        });
    }

    /// 棚にある版が、いま開いている作品の決定版や世界と違うときの知らせ。
    fn shelf_gap(&self, x: &Value) -> Option<String> {
        let o = self.open.as_ref()?;
        let project = &o.snap.project.id;
        if x["about"]["kind"] == "world" {
            let w = o.snap.project.worlds.iter().find(|w| x["item"] == kai_core::relay::shelf_item(project, &w.id))?;
            return (x["seq"] != w.generation).then(|| "出した後に、世界が変わっています".into());
        }
        let asset = o.snap.state.assets.iter().find(|a| x["item"] == kai_core::relay::shelf_item(project, &a.id))?;
        let last = o.finals.get(&asset.id)?.last.as_ref().ok()?;
        match last.as_ref().and_then(|f| f.revision_id.as_ref()).and_then(|id| o.revision(id)) {
            None => Some("いまは決定版ではありません".into()),
            Some(r) if x["about"]["number"] != r.number => Some(format!("いまの決定版は r{}", r.number)),
            Some(_) => None,
        }
    }

    pub fn phone_news(&mut self, n: News) {
        let p = &mut self.phone;
        // 裏で返事と依頼を待つ処理の知らせは、押したボタンの結果ではない
        if !matches!(n, News::Replies(_) | News::Asks(..)) {
            p.busy = false;
            p.showing = false;
        }
        let failed = match n {
            News::Settings(Ok(v)) => {
                p.on = v["configured"] == true;
                if let Some(u) = v["url"].as_str() {
                    p.url = u.into();
                }
                p.settings = v;
                None
            }
            News::State(Ok(v)) => {
                p.state = v;
                None
            }
            News::Code(Ok(c)) => {
                p.code = Some((c, Instant::now()));
                None
            }
            News::Shared(Ok(v)) => {
                p.state = Value::Null;
                self.say(format!("{} を送りました。スマホで開けます", v["title"].as_str().unwrap_or("レビュー")), GOOD);
                None
            }
            News::Shelved(Ok((title, v))) => {
                p.state = v;
                self.say(format!("{title} を棚へ送りました"), GOOD);
                None
            }
            News::Replies(v) => {
                for r in v["received"].as_array().into_iter().flatten() {
                    let n = r["review"]["reply"]["comments"].as_array().map_or(0, Vec::len);
                    self.say(format!("スマホの返事を受け取りました: {} (コメント {n} 件)", r["project"].as_str().unwrap_or("")), ACCENT);
                }
                None
            }
            News::Asks(news, state) => {
                // まだ一覧を読んでいなければ、そのままにする
                if let Some(s) = state.filter(|_| !p.state.is_null()) {
                    p.state = s;
                }
                for a in news.as_array().into_iter().flatten() {
                    let (text, color) = match a["state"].as_str() {
                        Some("started") => ("スマホに頼まれた絵を描き始めました".into(), ACCENT),
                        Some("done") => (
                            format!(
                                "スマホに頼まれた絵ができました: {}・{}",
                                a["world"].as_str().unwrap_or(""),
                                a["place"].as_str().unwrap_or("")
                            ),
                            GOOD,
                        ),
                        Some("failed") => {
                            (format!("スマホに頼まれた絵を描けませんでした: {}", a["error"]["message"].as_str().unwrap_or("")), WARN)
                        }
                        _ => ("スマホからの依頼を取り消しました".into(), MUTED),
                    };
                    self.say(text, color);
                }
                None
            }
            News::Settings(Err(e)) | News::State(Err(e)) | News::Code(Err(e)) | News::Shared(Err(e)) | News::Shelved(Err(e)) => {
                Some(e.message)
            }
        };
        if let Some(e) = failed {
            // 世界は「撮影」から送るので、理由が見えるよう窓を開く
            self.phone.show = true;
            self.phone.trouble = e;
        }
    }

    pub fn phone_window(&mut self, ctx: &egui::Context) {
        if !self.phone.show {
            return;
        }
        let mut open = true;
        egui::Window::new("スマホへ送る")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos([290.0, 88.0])
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.set_width(460.0);
                // 窓は初めの大きさを覚えるので、上限だけでなく下限も渡して、画面に収まる所まで広げる
                let height = (ctx.content_rect().height() - 140.0).max(120.0);
                egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).show(ui, |ui| {
                    self.send_ui(ui);
                    self.phone_ui(ui);
                });
            });
        self.phone.show = open;
    }

    pub fn phone_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let idle = !self.phone.busy;
        if !self.phone.trouble.is_empty() {
            ui.add(egui::Label::new(RichText::new(&self.phone.trouble).color(BAD)).wrap());
        }
        ui.label(RichText::new("自分の Cloudflare に置いた預かり先を通して、レビューを届け、返事を受け取ります。").color(MUTED));
        ui.horizontal(|ui| {
            ui.label("宛先");
            ui.add(egui::TextEdit::singleline(&mut self.phone.url).hint_text("https://kai-review.….workers.dev").desired_width(300.0));
            let same = self.phone.settings["url"] == self.phone.url.as_str();
            if ui.add_enabled(idle && !same, egui::Button::new("設定する")).clicked() {
                let url = self.phone.url.clone();
                self.phone.state = Value::Null;
                self.phone_task(&ctx, move |k| News::Settings(k.relay_setup(&url)));
            }
        });
        if !self.phone.on {
            ui.label(RichText::new("未設定です。設定するまで、界は通信しません。").color(WARN));
            return;
        }
        ui.horizontal(|ui| {
            let hash = self.phone.settings["key_hash"].as_str().unwrap_or("").to_string();
            ui.label("預かり先に入れる値 (PC_KEY_HASH)");
            if ui.button("コピー").on_hover_text(&hash).clicked() {
                ctx.copy_text(hash);
            }
        });
        let mut allow = self.phone.settings["allow_ai"] == true;
        if ui
            .add_enabled(idle, egui::Checkbox::new(&mut allow, "AI からの送信を許す"))
            .on_hover_text("外出先から AI に「スマホで見せて」と頼めるようになる")
            .changed()
        {
            self.phone_task(&ctx, move |k| News::Settings(k.relay_allow_ai(allow).and_then(|()| k.relay_settings())));
        }
        let mut accept = self.phone.settings["accept_asks"] == true;
        if ui
            .add_enabled(idle, egui::Checkbox::new(&mut accept, "スマホからの依頼を受け取る"))
            .on_hover_text("登録したスマホで窓の場所を選ぶと、界が開いている間に、この PC が静止画を描いて返す")
            .changed()
        {
            self.phone_task(&ctx, move |k| News::Settings(k.relay_accept_asks(accept).and_then(|()| k.relay_settings())));
        }

        ui.separator();
        ui.horizontal(|ui| {
            if ui.add_enabled(idle, egui::Button::new("登録コードを出す")).clicked() {
                self.phone_task(&ctx, |k| News::Code(k.relay_code()));
            }
            if ui.add_enabled(idle, egui::Button::new("一覧を読み直す")).clicked() {
                self.phone_task(&ctx, |k| News::State(k.relay_state()));
            }
            if self.phone.busy {
                ui.spinner();
            }
        });
        if let Some((code, at)) = &self.phone.code {
            let left = Duration::from_secs(600).saturating_sub(at.elapsed()).as_secs();
            if left == 0 {
                self.phone.code = None;
            } else {
                ui.label(RichText::new(format!("{}-{}", &code[..4], &code[4..])).monospace().size(34.0).color(ACCENT));
                ui.label(
                    RichText::new(format!(
                        "スマホで宛先を開き、この文字を入れてください。あと {} 分 {} 秒、1 台だけ",
                        left / 60,
                        left % 60
                    ))
                    .color(MUTED),
                );
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
        let list = |k: &str| self.phone.state[k].as_array().cloned().unwrap_or_default();
        let (shares, devices) = (list("shares"), list("devices"));
        if self.phone.state.is_null() {
            ui.label(RichText::new("預けているものは「一覧を読み直す」で見られます。").color(MUTED));
        } else {
            ui.strong("スマホの棚");
            let shelf = self.phone.state["shelf"].as_array().cloned();
            if shelf.is_none() {
                ui.label(RichText::new("預かり先が古く、棚に対応していません。").color(WARN));
            } else if self.phone.state["shelf_ready"] == false {
                ui.label(RichText::new("棚の置き場所 (R2) がまだ用意されていません。").color(WARN));
            } else if shelf.as_ref().is_some_and(Vec::is_empty) {
                ui.label(RichText::new("ありません").color(MUTED));
            }
            for x in shelf.iter().flatten() {
                ui.horizontal_wrapped(|ui| {
                    let name = x["about"]["model"].as_str().unwrap_or("");
                    ui.label(if x["about"]["kind"] == "world" {
                        format!("世界「{name}」")
                    } else {
                        format!("{name} r{}", x["about"]["number"])
                    });
                    ui.label(RichText::new(x["about"]["project"].as_str().unwrap_or("")).color(MUTED).size(12.0));
                    if let Some(t) = self.shelf_gap(x) {
                        ui.label(RichText::new(t).color(WARN).size(12.0));
                    }
                    if self.confirm(ui, "棚から外す", x["shelf_id"].as_str().unwrap_or("")) {
                        let id = x["shelf_id"].as_str().unwrap_or("").to_string();
                        self.phone_task(&ctx, move |k| News::State(k.remove_from_shelf(&id).and_then(|()| k.relay_state())));
                    }
                });
            }
            self.asks_ui(ui);
            ui.strong("預けているレビュー");
            let live: Vec<&Value> = shares.iter().filter(|s| s["state"] == "ready").collect();
            if live.is_empty() {
                ui.label(RichText::new("ありません").color(MUTED));
            }
            for s in live {
                ui.horizontal(|ui| {
                    ui.label(s["title"].as_str().unwrap_or(""));
                    ui.label(RichText::new(format!("{} まで", local(s["expires_at"].as_str().unwrap_or("")))).color(MUTED).size(12.0));
                    if ui.button("リンク").on_hover_text("リンクをコピー").clicked() {
                        ctx.copy_text(s["url"].as_str().unwrap_or("").into());
                    }
                    if self.confirm(ui, "取り消す", s["share_id"].as_str().unwrap_or("")) {
                        let id = s["share_id"].as_str().unwrap_or("").to_string();
                        self.phone_task(&ctx, move |k| News::State(k.revoke_share(&id).and_then(|()| k.relay_state())));
                    }
                });
            }
            ui.strong("登録した端末");
            if devices.is_empty() {
                ui.label(RichText::new("ありません").color(MUTED));
            }
            for d in &devices {
                ui.horizontal(|ui| {
                    ui.label(d["name"].as_str().unwrap_or(""));
                    ui.label(RichText::new(format!("登録 {}", local(d["registered_at"].as_str().unwrap_or("")))).color(MUTED).size(12.0));
                    if self.confirm(ui, "外す", d["device_id"].as_str().unwrap_or("")) {
                        let id = d["device_id"].as_str().unwrap_or("").to_string();
                        self.phone_task(&ctx, move |k| News::State(k.remove_device(&id).and_then(|()| k.relay_state())));
                    }
                });
            }
        }
        ui.separator();
        if self.confirm(ui, "この PC の設定を消す", "settings") {
            self.phone = Phone { show: true, opened: self.phone.opened.clone(), ..Default::default() };
            self.phone_task(&ctx, |k| News::Settings(k.relay_forget().and_then(|()| k.relay_settings())));
        }
    }

    /// スマホからの依頼と、その結果。
    fn asks_ui(&mut self, ui: &mut egui::Ui) {
        ui.strong("スマホからの依頼");
        let Some(asks) = self.phone.state["asks"].as_array().cloned() else {
            ui.label(RichText::new("預かり先が古く、依頼に対応していません。").color(WARN));
            return;
        };
        if asks.is_empty() {
            ui.label(RichText::new("ありません").color(MUTED));
        }
        let mut show = None;
        for a in asks.iter().take(10) {
            ui.horizontal_wrapped(|ui| {
                let (state, color) = match a["state"].as_str() {
                    Some("waiting") => ("待機", MUTED),
                    Some("taken") => ("実行中", ACCENT),
                    Some("done") => ("完了", GOOD),
                    Some("failed") => ("失敗", BAD),
                    _ => ("取り消し", MUTED),
                };
                ui.label(RichText::new(state).color(color));
                ui.label(format!("{}・{}", a["about"]["model"].as_str().unwrap_or(""), a["about"]["place"].as_str().unwrap_or("")));
                let when = local(a["asked_at"].as_str().unwrap_or(""));
                ui.label(RichText::new(format!("{}　{when}", a["about"]["project"].as_str().unwrap_or(""))).color(MUTED).size(12.0));
                // 絵は作品のフォルダにある。開いている作品のものだけ、ここから場所を開ける
                let job = self.open.as_ref().and_then(|o| o.jobs.iter().find(|j| a["ask_id"] == j.request_id.as_deref().unwrap_or("-")));
                match job.map(|j| (j.result.as_ref().and_then(|r| r["path"].as_str()), &j.message)) {
                    Some((Some(path), _)) if ui.small_button("絵の場所を開く").on_hover_text(path).clicked() => {
                        show = Some(path.to_string())
                    }
                    Some((None, why)) if a["state"] == "failed" => drop(ui.label(RichText::new(why).color(MUTED).size(12.0))),
                    None if a["state"] == "failed" => {
                        let why = match a["reason"].as_str() {
                            Some("changed") => "窓に出した後に、世界が変わりました",
                            Some("missing") => "窓を出した作品か、描いた絵が見つかりません",
                            Some("incomplete") => "描けないものがありました",
                            Some("interrupted") => "描いている途中で、界が閉じました",
                            Some("full") => "預かり先に絵を置けませんでした",
                            _ => "作品を開くと、「処理」に理由があります",
                        };
                        ui.label(RichText::new(why).color(MUTED).size(12.0));
                    }
                    _ => {}
                }
            });
        }
        if let Some(path) = show {
            self.act("場所を開く", |k, s, _| k.show_file(s, &path));
        }
    }

    /// 1 度目で聞き返し、2 度目で実行する。
    fn confirm(&mut self, ui: &mut egui::Ui, label: &str, id: &str) -> bool {
        let asked = self.phone.sure.as_deref() == Some(id);
        let text = if asked { RichText::new(format!("本当に{label}")).color(BAD) } else { RichText::new(label) };
        if !ui.add_enabled(!self.phone.busy, egui::Button::new(text)).clicked() {
            return false;
        }
        self.phone.sure = (!asked).then(|| id.to_string());
        asked
    }
}
