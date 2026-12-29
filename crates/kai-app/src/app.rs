use crate::viewport::Viewport;
use crate::watch::{self, News, Watch};
use eframe::egui::{self, Color32};
use kai_core::geom::{Model, Transform};
use kai_core::job::Job;
use kai_core::library::SCALES;
use kai_core::model::{Asset, Node, Recipe, Revision};
use kai_core::service::{ImportParams, JobOptions, NodePatch, world_matrix};
use kai_core::store::Snapshot;
use kai_core::{Edit, Kai, KaiError, Store};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

pub const ACCENT: Color32 = Color32::from_rgb(87, 179, 201);
pub const GOOD: Color32 = Color32::from_rgb(127, 191, 143);
pub const WARN: Color32 = Color32::from_rgb(222, 176, 98);
pub const BAD: Color32 = Color32::from_rgb(226, 130, 119);
pub const MUTED: Color32 = Color32::from_rgb(150, 157, 166);

/// 裏の処理から画面への知らせ。
pub enum Msg {
    Engines(Value),
    Import(PathBuf),
    OpenFolder(PathBuf),
    /// 裏で作った作品
    Opened(Result<Store, KaiError>),
    /// 何回目に読んだ一覧か
    Works(u64, Result<Vec<Value>, KaiError>),
    /// 作品の場所と表紙
    Cover(PathBuf, Option<egui::IconData>),
    Done(Result<String, KaiError>),
    Production(PathBuf, crate::production::Answer),
    Phone(crate::phone::News),
    World(crate::world::News),
    Takeover(crate::takeover::News),
    /// 選ぶのをやめた
    Nothing,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Compare {
    SideBySide,
    Overlay,
}

pub struct Open {
    pub store: Store,
    pub snap: Snapshot,
    pub watch: Watch,
    pub history: Option<crate::history::Panel>,
    pub surface: crate::production::Surface,
    pub revisions: HashMap<String, Vec<Revision>>,
    pub models: HashMap<String, Result<Arc<Model>, KaiError>>,
    pub jobs: Vec<Job>,
    pub reviews: Vec<kai_core::review::Review>,
    pub finals: HashMap<String, watch::Decision>,
    pub selected: Option<String>,
    /// 動かしている途中の値。確定するまで保存しない
    pub draft: Option<(String, Transform)>,
    pub draft_name: Option<(String, String)>,
    pub draft_recipe: Option<(String, Recipe)>,
    pub draft_material: Option<(String, kai_core::geom::Material)>,
    pub compare: Option<(String, String, Compare)>,
    pub time: f32,
    pub playing: bool,
    /// 入力途中のものを捨てる残りフレーム数。捨てた入力欄が、最後に古い値を確定するのを防ぐ
    pub discard: u8,
}

pub struct Note {
    pub text: String,
    pub color: Color32,
    pub at: Instant,
}

pub struct App {
    pub kai: Kai,
    pub open: Option<Open>,
    pub view: Viewport,
    pub notes: Vec<Note>,
    pub engines: Value,
    pub tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub new_name: Option<String>,
    /// 見本を作っている
    pub making: bool,
    pub production_pending: bool,
    /// ホームを出している。作品は開いたままのことがある
    pub home: bool,
    /// ホームに並べる作品。読み終わるまで None
    pub works: Option<Result<Vec<Value>, KaiError>>,
    pub round: u64,
    pub covers: HashMap<PathBuf, Option<egui::TextureHandle>>,
    /// 開いている設定のページ
    pub page: Option<crate::settings::Page>,
    pub palette: Option<crate::commands::Palette>,
    pub prefs: kai_core::library::Settings,
    /// 下の欄を広げている
    pub bottom: bool,
    /// 処理の途中で閉じてよいかを聞いている
    pub closing: bool,
    leave: bool,
    pub part_form: Option<crate::panels::PartForm>,
    /// 前の置き場からの引き継ぎ
    pub takeover: crate::takeover::Takeover,
    /// スマホの返事を貼る窓
    pub reply: Option<String>,
    /// スマホへの受け渡しの窓
    pub phone: crate::phone::Phone,
    pub tab: crate::panels::Tab,
    pub memory: (Instant, Option<u64>),
    /// 造形・世界・撮影
    pub stage: crate::world::Stage,
    pub studio: crate::world::Studio,
    /// 入力途中の名前 (ID ごと)
    pub names: HashMap<String, String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, kai: Kai, project: Option<PathBuf>) -> Result<Self, String> {
        style(&cc.egui_ctx);
        let rs = cc.wgpu_render_state.as_ref().ok_or("GPU を初期化できませんでした")?;
        let (tx, rx) = channel();
        let (prefs, trouble) = kai.settings();
        cc.egui_ctx.set_zoom_factor(prefs.scale);
        let mut view = Viewport::new(rs);
        view.grid = prefs.grid;
        let mut app = Self {
            view,
            takeover: crate::takeover::Takeover::new(&kai),
            kai,
            open: None,
            notes: vec![],
            engines: Value::Null,
            tx,
            rx,
            new_name: None,
            making: false,
            production_pending: false,
            home: true,
            works: None,
            round: 0,
            covers: HashMap::new(),
            page: None,
            palette: None,
            bottom: false,
            closing: false,
            leave: false,
            part_form: None,
            reply: None,
            phone: Default::default(),
            tab: crate::panels::Tab::Jobs,
            memory: (Instant::now(), None),
            stage: crate::world::Stage::Modeling,
            studio: crate::world::Studio::new(prefs.quality),
            names: HashMap::new(),
            prefs,
        };
        if let Some(e) = trouble {
            app.say(e.message, WARN);
        }
        app.background(&cc.egui_ctx, |kai| Msg::Engines(kai.engines()));
        crate::phone::watch(&app.kai, &app.tx, &cc.egui_ctx, app.phone.opened.clone());
        if let Some(p) = project {
            app.open_folder(&cc.egui_ctx, p);
        }
        if app.home {
            app.read_works(&cc.egui_ctx);
        }
        Ok(app)
    }

    pub fn background(&self, ctx: &egui::Context, f: impl FnOnce(&Kai) -> Msg + Send + 'static) {
        let (kai, tx, ctx) = (self.kai.clone(), self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(f(&kai));
            ctx.request_repaint();
        });
    }

    pub fn say(&mut self, text: impl Into<String>, color: Color32) {
        self.notes.push(Note { text: text.into(), color, at: Instant::now() });
        let extra = self.notes.len().saturating_sub(5);
        self.notes.drain(..extra);
    }

    pub fn open_folder(&mut self, ctx: &egui::Context, p: PathBuf) {
        let r = Store::open(&p);
        self.open_store(ctx, r);
    }

    pub fn open_store(&mut self, ctx: &egui::Context, r: Result<Store, KaiError>) {
        match r.and_then(|s| Ok((s.load()?, s))) {
            Ok((snap, store)) => {
                for w in &snap.warnings {
                    self.say(w.clone(), WARN);
                }
                self.view.reset();
                // 裏で動いている仕事の結果は、前の作品のものなので受け取らない
                self.studio = crate::world::Studio::new(self.prefs.quality);
                self.names.clear();
                self.home = false;
                self.page = None;
                self.new_name = None;
                let before = self.prefs.clone();
                self.kai.remember(&mut self.prefs, &store);
                if self.prefs != before {
                    self.keep_prefs();
                }
                *self.phone.opened.lock().unwrap() = Some(store.clone());
                self.open = Some(Open {
                    watch: watch::start(self.kai.clone(), store.clone(), ctx.clone()),
                    snap,
                    store,
                    revisions: HashMap::new(),
                    models: HashMap::new(),
                    jobs: vec![],
                    reviews: vec![],
                    finals: HashMap::new(),
                    selected: None,
                    history: None,
                    surface: Default::default(),
                    draft: None,
                    draft_name: None,
                    draft_recipe: None,
                    draft_material: None,
                    compare: None,
                    time: 0.0,
                    playing: false,
                    discard: 0,
                });
            }
            Err(e) => self.say(e.message, BAD),
        }
    }

    /// 編集を 1 つ実行する。画面で見ていた世代を必ず渡し、先に入った編集を消さない (INV-003)。
    pub fn act<T>(&mut self, label: &str, f: impl FnOnce(&Kai, &Store, &Edit) -> Result<T, KaiError>) -> Option<T> {
        let open = self.open.as_mut()?;
        let edit =
            Edit { label: label.into(), origin: "ui".into(), base_generation: Some(open.snap.project.generation), ..Default::default() };
        let r = f(&self.kai, &open.store, &edit);
        if let Ok(s) = open.store.load() {
            open.snap = s;
        }
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                let text = if e.code == "conflict" {
                    "ほかの編集が先に入ったため、最新の状態を読み直しました。もう一度操作してください".into()
                } else {
                    e.message
                };
                self.say(text, BAD);
                None
            }
        }
    }

    pub fn patch(&mut self, label: &str, node: &str, p: NodePatch) {
        self.act(label, |k, s, e| k.update_node(s, e, node, p));
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Engines(v) => self.engines = v,
                Msg::OpenFolder(p) => self.open_folder(ctx, p),
                Msg::Import(p) if self.home || self.open.is_none() => self.import_as_new(ctx, p),
                Msg::Import(p) => self.import(ctx, p),
                Msg::Opened(r) => {
                    self.making = false;
                    let ok = r.is_ok();
                    self.open_store(ctx, r);
                    if ok {
                        self.say("見本を作りました。上の「世界」を押すと、雪の峠に置いた様子を見られます", GOOD);
                    }
                }
                Msg::Works(round, r) if round == self.round => self.works = Some(r),
                Msg::Works(..) => {}
                Msg::Cover(at, picture) => {
                    let texture = picture.map(|p| {
                        let image = egui::ColorImage::from_rgba_unmultiplied([p.width as usize, p.height as usize], &p.rgba);
                        ctx.load_texture(format!("cover {}", at.display()), image, egui::TextureOptions::LINEAR)
                    });
                    self.covers.insert(at, texture);
                }
                Msg::Production(root, answer) => {
                    let same = self.open.as_ref().is_some_and(|o| o.store.root() == root);
                    self.production_result(if same { answer } else { None });
                }
                Msg::Done(Ok(s)) => self.say(s, GOOD),
                Msg::Done(Err(e)) => self.say(e.message, BAD),
                Msg::Phone(n) => self.phone_news(n),
                Msg::World(n) => self.studio_news(n),
                Msg::Takeover(n) => self.takeover_news(ctx, n),
                Msg::Nothing => {}
            }
        }
        let Some(open) = &mut self.open else { return };
        let mut notes = Vec::new();
        while let Ok(n) = open.watch.news.try_recv() {
            match n {
                News::Scene(s) => {
                    // 自分の編集の直後に、それより古い知らせが届くことがある
                    // 造形と世界の世代は別に進み、どちらも戻らない
                    let age = |s: &Snapshot| (s.project.generation, s.project.worlds.iter().map(|w| w.generation).sum::<u64>());
                    let (new, old) = (age(&s), age(&open.snap));
                    if new.0 >= old.0 && new.1 >= old.1 {
                        if s.project.generation > open.snap.project.generation && s.state.origin != "ui" {
                            notes.push((format!("{}: {}", origin_name(&s.state.origin), s.state.label), ACCENT));
                        }
                        // 触っている最中のモデルが先に変えられたら、古い値を元にした入力は確定させない (INV-003)
                        let touched: Vec<&String> = [
                            open.draft.as_ref().map(|d| &d.0),
                            open.draft_name.as_ref().map(|d| &d.0),
                            open.draft_material.as_ref().map(|d| &d.0),
                            open.selected.as_ref(),
                        ]
                        .into_iter()
                        .flatten()
                        .collect();
                        let find = |s: &Snapshot, id: &str| s.state.nodes.iter().find(|n| n.id == id).cloned();
                        let editing = open.draft.is_some()
                            || open.draft_name.is_some()
                            || open.draft_material.is_some()
                            || ctx.egui_wants_keyboard_input();
                        if editing && touched.iter().any(|id| find(&open.snap, id) != find(&s, id)) {
                            open.draft = None;
                            open.draft_name = None;
                            open.draft_material = None;
                            open.discard = 3;
                            self.view.release();
                            ctx.memory_mut(|m| {
                                if let Some(id) = m.focused() {
                                    m.surrender_focus(id);
                                }
                            });
                            notes.push(("編集中のモデルがほかで変更されたため、入力を取り消して最新の状態を表示しました".into(), WARN));
                        }
                        open.snap = *s;
                    }
                    if open.selected.as_ref().is_some_and(|id| !open.snap.state.nodes.iter().any(|n| n.id == *id)) {
                        open.selected = None;
                    }
                }
                News::Revisions(r) => open.revisions = r,
                News::Jobs(new) => {
                    for j in &new {
                        let before = open.jobs.iter().find(|x| x.id == j.id);
                        // 依頼の結果は、スマホへ届いたかどうかと一緒に知らせる
                        let asked = j.kind == kai_core::asks::KIND;
                        if !asked && j.status.is_done() && before.is_some_and(|b| !b.status.is_done()) {
                            let ok = j.status == kai_core::job::JobStatus::Succeeded;
                            notes.push((
                                format!("{}: {}", crate::panels::job_name(j), if ok { "完了しました" } else { &j.message }),
                                if ok { GOOD } else { BAD },
                            ));
                        }
                    }
                    open.jobs = new;
                }
                News::Model(id, m) => {
                    if let Err(e) = &m {
                        notes.push((e.message.clone(), BAD));
                    }
                    open.models.insert(id, m);
                }
                News::Reviews(r) => open.reviews = r,
                News::Finals(f) => open.finals = f,
                News::Trouble(e) => notes.push((e.message, BAD)),
            }
        }
        for (t, c) in notes {
            self.say(t, c);
        }
    }

    /// 人が選んだファイルを複製して取り込む。
    pub fn import(&mut self, ctx: &egui::Context, p: PathBuf) {
        let Some(open) = &self.open else { return };
        let store = open.store.clone();
        self.background(ctx, move |kai| {
            Msg::Done((|| {
                let path = kai.copy_into_imports(&store, &p)?;
                let edit = Edit { label: "取り込み".into(), origin: "ui".into(), ..Default::default() };
                kai.import(
                    &store,
                    &edit,
                    ImportParams {
                        path,
                        source_path: None,
                        solid_path: None,
                        made_with: None,
                        name: None,
                        asset_id: None,
                        prompt: None,
                        note: None,
                    },
                    JobOptions::default(),
                )?;
                Ok("取り込みを受け付けました".into())
            })())
        });
    }
}

impl App {
    /// 窓に落としたファイルを取り込む。
    fn dropped(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        for p in files {
            let kind = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            if ["glb", "blend"].contains(&kind.as_str()) {
                let _ = self.tx.send(Msg::Import(p));
            } else {
                self.say("取り込めるのは .glb と .blend です。HDRI は「世界」の「空と太陽」から選べます", WARN);
            }
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            egui::Area::new(egui::Id::unique("drop")).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                egui::Frame::popup(ui.style()).inner_margin(24.0).stroke((2.0, ACCENT)).show(ui, |ui| {
                    ui.label(egui::RichText::new("ここに離すと取り込みます (.glb / .blend)").size(16.0));
                });
            });
        }
    }

    /// 自分が始めた処理は、閉じると止まる。黙って止めない。
    fn before_closing(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.leave && (self.production_pending || self.kai.working()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = true;
        }
        if !self.closing {
            return;
        }
        crate::panels::window("処理が動いています").show(ctx, |ui| {
            ui.label("いま閉じると、動いている処理は止まります。作品は保存済みです。");
            ui.horizontal(|ui| {
                if ui.button("閉じずに待つ").clicked() {
                    self.closing = false;
                }
                if ui.button(egui::RichText::new("処理を止めて閉じる").color(BAD)).clicked() {
                    self.closing = false;
                    self.leave = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    }
}

pub fn origin_name(o: &str) -> &'static str {
    match o {
        "mcp" => "AI の操作",
        "cli" => "コマンドの操作",
        "ui" => "画面の操作",
        "phone" => "スマホの操作",
        _ => "界",
    }
}

impl Open {
    pub fn node(&self) -> Option<&Node> {
        self.selected.as_ref().and_then(|id| self.snap.state.nodes.iter().find(|n| n.id == *id))
    }
    pub fn asset(&self, id: &str) -> Option<&Asset> {
        self.snap.state.assets.iter().find(|a| a.id == id)
    }
    pub fn revision(&self, id: &str) -> Option<&Revision> {
        self.revisions.values().flatten().find(|r| r.id == id)
    }
    pub fn current(&self, n: &Node) -> Option<&Revision> {
        self.revision(&self.asset(n.asset.as_ref()?)?.current)
    }
    pub fn model(&self, rev: &str) -> Option<&Arc<Model>> {
        self.models.get(rev)?.as_ref().ok()
    }
    /// 途中の値と再生時刻を反映したノード。
    pub fn live_nodes(&self) -> Vec<Node> {
        let mut nodes = self.snap.state.nodes.clone();
        if let Some((id, t)) = &self.draft
            && let Some(n) = nodes.iter_mut().find(|n| n.id == *id)
        {
            n.transform = *t;
            n.keyframes.clear();
        }
        nodes
    }
    pub fn world(&self, nodes: &[Node], id: &str) -> glam::Mat4 {
        world_matrix(nodes, id, (self.playing || self.time > 0.0).then_some(self.time))
    }
    pub fn duration(&self) -> f32 {
        self.snap.state.nodes.iter().filter_map(|n| n.keyframes.last()).fold(0.0, |a, k| a.max(k.time))
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        if self.memory.0.elapsed().as_secs() >= 2 || self.memory.1.is_none() {
            self.memory = (Instant::now(), kai_core::process::own_memory());
        }
        if let Some(o) = &mut self.open
            && o.playing
        {
            o.time += ctx.input(|i| i.stable_dt).min(0.1);
            let d = o.duration();
            if d <= 0.0 {
                o.playing = false;
            } else if o.time > d {
                o.time %= d;
            }
            ctx.request_repaint();
        }
        if let Some(o) = &mut self.open {
            o.discard = o.discard.saturating_sub(1);
        }
        if self.studio.playing {
            self.studio.play(ctx.input(|i| i.stable_dt).min(0.1));
            ctx.request_repaint();
        }
        self.studio_step(&ctx);
        self.dropped(&ctx);
        self.before_closing(&ctx);
        // 拡大率は egui のキー (Ctrl と + / -) でも変わる。どちらで変えても覚える
        let scale = ctx.zoom_factor().clamp(*SCALES.start(), *SCALES.end());
        if (scale - self.prefs.scale).abs() > 0.001 {
            self.prefs.scale = scale;
            ctx.set_zoom_factor(scale);
            self.keep_prefs();
        }
        self.shortcuts(&ctx);
        self.top(ui);
        if let Some(page) = self.page {
            self.settings_ui(ui, page);
        } else if self.home || self.open.is_none() {
            egui::CentralPanel::default().show(ui, |ui| self.home_ui(ui));
        } else {
            self.panels(ui);
            self.viewport(ui, frame);
        }
        self.dialogs(&ctx);
        self.phone_window(&ctx);
        self.world_window(&ctx);
        self.palette_window(&ctx);
        self.toasts(&ctx);
    }

    fn on_exit(&mut self) {
        // 自分が始めた Blender を残さない (INV-012)
        self.kai.shutdown();
    }
}

fn style(ctx: &egui::Context) {
    // 日本語の字形は OS のフォントを読む。再配布はしない
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    for (file, index) in [("YuGothM.ttc", 1), ("meiryo.ttc", 2), ("msgothic.ttc", 1)] {
        if let Ok(bytes) = std::fs::read(format!("{win}\\Fonts\\{file}")) {
            let mut fonts = egui::FontDefinitions::default();
            let mut data = egui::FontData::from_owned(bytes);
            data.index = index;
            fonts.font_data.insert("jp".into(), Arc::new(data));
            for f in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(f).or_default().insert(0, "jp".into());
            }
            ctx.set_fonts(fonts);
            break;
        }
    }
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = Color32::from_rgb(32, 35, 39);
        v.window_fill = Color32::from_rgb(38, 42, 47);
        v.extreme_bg_color = Color32::from_rgb(23, 25, 28);
        v.faint_bg_color = Color32::from_rgb(38, 42, 47);
        v.override_text_color = Some(Color32::from_rgb(218, 222, 227));
        v.selection.bg_fill = Color32::from_rgb(42, 84, 98);
        v.selection.stroke.color = Color32::from_rgb(225, 244, 249);
        v.widgets.noninteractive.bg_stroke.color = Color32::from_rgb(52, 57, 63);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(48, 53, 59);
        v.widgets.inactive.bg_fill = Color32::from_rgb(48, 53, 59);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(60, 67, 74);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(42, 84, 98);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = 5.0.into();
        }
        v.window_corner_radius = 8.0.into();
        v.menu_corner_radius = 6.0.into();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(9.0, 4.0);
        for (style, size) in [
            (egui::TextStyle::Body, 13.5),
            (egui::TextStyle::Button, 13.5),
            (egui::TextStyle::Small, 11.5),
            (egui::TextStyle::Heading, 19.0),
            (egui::TextStyle::Monospace, 12.5),
        ] {
            if let Some(f) = s.text_styles.get_mut(&style) {
                f.size = size;
            }
        }
    });
}
