//! 操作の一覧。メニュー・コマンドパレット・ショートカット・ショートカットの表は、すべてここから作る (ADR 0020)。

use crate::app::{ACCENT, App, GOOD, MUTED, Msg, WARN};
use crate::settings::Page;
use crate::viewport::Mode;
use crate::world::{Pick, Stage};
use eframe::egui::{self, Key, Modifiers, RichText};
use kai_core::geom::Primitive;
use kai_core::world::WorldOp;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Menu {
    File,
    Edit,
    View,
    Act,
    Help,
}

pub const MENUS: [(Menu, &str); 5] =
    [(Menu::File, "ファイル"), (Menu::Edit, "編集"), (Menu::View, "表示"), (Menu::Act, "操作"), (Menu::Help, "ヘルプ")];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    New,
    Sample,
    OpenFolder,
    Import,
    Export,
    Views,
    Home,
    ShowWork,
    Settings,
    Quit,
    History,
    Measure,
    Undo,
    Redo,
    Remove,
    Palette,
    Modeling,
    World,
    Cinema,
    Fit,
    Front,
    Right,
    Top,
    Ortho,
    Wire,
    Grid,
    Bottom,
    MoveTool,
    AddBox,
    AddSphere,
    AddCylinder,
    AddPlane,
    Part,
    NewWorld,
    Effects,
    Still,
    Movie,
    Play,
    Final,
    Phone,
    Window,
    Reply,
    Keys,
    Ai,
    Diagnose,
    About,
}

pub struct Entry {
    pub cmd: Cmd,
    pub menu: Menu,
    pub name: &'static str,
    pub keys: Option<(Modifiers, Key)>,
    /// 名前のほかに、パレットで見つかる言葉
    words: &'static str,
    /// メニューで、この前に線を引く
    split: bool,
}

const C: Modifiers = Modifiers::CTRL;
const N: Modifiers = Modifiers::NONE;

const fn e(cmd: Cmd, menu: Menu, name: &'static str, keys: Option<(Modifiers, Key)>, words: &'static str, split: bool) -> Entry {
    Entry { cmd, menu, name, keys, words, split }
}

pub const LIST: &[Entry] = &[
    e(Cmd::New, Menu::File, "新しい作品…", Some((C, Key::N)), "new 新規 作る", false),
    e(Cmd::Sample, Menu::File, "見本から始める", None, "sample example テンプレート", false),
    e(Cmd::OpenFolder, Menu::File, "ほかのフォルダを開く…", Some((C, Key::O)), "open 開く", false),
    e(Cmd::Home, Menu::File, "ホームに戻る", Some((C, Key::H)), "home 閉じる 一覧 最近の作品", false),
    e(Cmd::Import, Menu::File, "取り込む…", Some((C, Key::I)), "import glb blend 読み込む", true),
    e(Cmd::Views, Menu::File, "選んだ版を4方向から書き出す", None, "正面 右 上 斜め 画像 PNG 四方向 正投影", false),
    e(Cmd::Export, Menu::File, "シーンを GLB に書き出す", Some((C, Key::E)), "export 保存 出力", false),
    e(Cmd::ShowWork, Menu::File, "作品のフォルダを開く", None, "folder explorer エクスプローラー", false),
    e(Cmd::Settings, Menu::File, "設定", Some((C, Key::Comma)), "settings preferences オプション", true),
    e(Cmd::Quit, Menu::File, "界を終了", Some((C, Key::Q)), "quit exit 閉じる", true),
    e(Cmd::Undo, Menu::Edit, "元に戻す", Some((C, Key::Z)), "undo 取り消す もどす", false),
    e(Cmd::Redo, Menu::Edit, "やり直す", Some((C, Key::Y)), "redo", false),
    e(Cmd::History, Menu::Edit, "操作履歴を見る", None, "history 履歴 変更 AI いつ 誰", false),
    e(Cmd::Remove, Menu::Edit, "選んだものを外す", Some((N, Key::Delete)), "delete remove 削除 消す", true),
    e(Cmd::Palette, Menu::Edit, "操作を探す…", Some((C, Key::K)), "command palette コマンド 検索", true),
    e(Cmd::Modeling, Menu::View, "造形", Some((C, Key::Num1)), "modeling モード モデル", false),
    e(Cmd::World, Menu::View, "世界", Some((C, Key::Num2)), "world モード 地形 空", false),
    e(Cmd::Cinema, Menu::View, "撮影", Some((C, Key::Num3)), "camera モード カメラ", false),
    e(Cmd::Fit, Menu::View, "画面に収める", Some((N, Key::F)), "fit zoom 全体 寄せる", true),
    e(Cmd::Front, Menu::View, "正面から見る", Some((N, Key::Num1)), "front", false),
    e(Cmd::Right, Menu::View, "右から見る", Some((N, Key::Num3)), "right 横", false),
    e(Cmd::Top, Menu::View, "上から見る", Some((N, Key::Num7)), "top", false),
    e(Cmd::Ortho, Menu::View, "正投影", Some((N, Key::Num5)), "orthographic 透視 平行", true),
    e(Cmd::Wire, Menu::View, "ワイヤー", Some((N, Key::W)), "wireframe ソリッド 線", false),
    e(Cmd::Grid, Menu::View, "グリッド", None, "grid 格子 床", false),
    e(Cmd::Measure, Menu::View, "計測と検証を見る", None, "measure 研究 面積 体積 寸法 サイズ メッシュ", true),
    e(Cmd::Bottom, Menu::View, "処理と動きの欄を広げる", Some((C, Key::J)), "jobs timeline 進み具合 下の欄", true),
    e(Cmd::MoveTool, Menu::Act, "移動の道具", Some((N, Key::G)), "move grab 動かす 選択", false),
    e(Cmd::AddBox, Menu::Act, "箱を追加", None, "box cube 立方体", true),
    e(Cmd::AddSphere, Menu::Act, "球を追加", None, "sphere", false),
    e(Cmd::AddCylinder, Menu::Act, "円柱を追加", None, "cylinder", false),
    e(Cmd::AddPlane, Menu::Act, "平面を追加", None, "plane 板", false),
    e(Cmd::Part, Menu::Act, "Blender・SolidCraft で部品を作る…", None, "blender solidcraft cad 生成", false),
    e(Cmd::NewWorld, Menu::Act, "新しい世界…", None, "world 地形", true),
    e(Cmd::Effects, Menu::Act, "物理と VFX…", None, "接地 斜面 拘束 飛散 雪 砂 土 風 重力 降雪 用途 遠景 植生", false),
    e(Cmd::Still, Menu::Act, "静止画を撮る", None, "render capture 写真 画像", false),
    e(Cmd::Movie, Menu::Act, "動画を書き出す", None, "movie video mp4 export 動き 録画", false),
    e(Cmd::Play, Menu::Act, "動きを再生・一時停止", Some((N, Key::Space)), "play stop アニメーション", false),
    e(Cmd::Final, Menu::Act, "この版を決定版にする", None, "final 決める", true),
    e(Cmd::Phone, Menu::Act, "スマホへ送る…", None, "phone iphone 棚 レビュー 送信", false),
    e(Cmd::Window, Menu::Act, "スマホの窓に出す", None, "phone iphone 世界 棚 全周 見回す 送信", false),
    e(Cmd::Reply, Menu::Act, "スマホの返事を貼る…", None, "reply コメント", false),
    e(Cmd::Keys, Menu::Help, "操作のしかたとショートカット", Some((N, Key::F1)), "help keyboard マウス 使い方", false),
    e(Cmd::Ai, Menu::Help, "AI とつなぐ", None, "claude codex mcp 接続", false),
    e(Cmd::Diagnose, Menu::Help, "診断", None, "gpu memory 不具合 メモリ", true),
    e(Cmd::About, Menu::Help, "界について", None, "about version 版", false),
];

pub fn entry(c: Cmd) -> &'static Entry {
    LIST.iter().find(|e| e.cmd == c).expect("一覧にある")
}

impl Entry {
    pub fn key_text(&self) -> String {
        let Some((m, k)) = self.keys else { return String::new() };
        let k = match k {
            Key::Comma => ",",
            Key::Space => "スペース",
            k => k.name(),
        };
        if m.ctrl { format!("Ctrl+{k}") } else { k.into() }
    }

    /// 入力した言葉の全部が、名前か言い換えに含まれるか。
    fn matches(&self, text: &str) -> bool {
        let menu = MENUS.iter().find(|m| m.0 == self.menu).expect("menu").1;
        let all = format!("{} {} {menu}", self.name, self.words).to_lowercase();
        text.to_lowercase().split_whitespace().all(|w| all.contains(w))
    }
}

#[derive(Default)]
pub struct Palette {
    text: String,
    at: usize,
    /// 1 回は描いた。開くために押したクリックで、すぐ閉じないようにする
    shown: bool,
}

impl App {
    /// いま使えない理由。使えるなら None。
    pub fn blocked(&self, c: Cmd) -> Option<&'static str> {
        use Cmd::*;
        if matches!(c, New | Sample | OpenFolder | Import | Settings | Quit | Palette | Phone | Keys | Ai | Diagnose | About) {
            return None;
        }
        if c == Home {
            return self.home.then_some("いまホームにいます");
        }
        let Some(o) = self.open.as_ref().filter(|_| !self.home) else { return Some("作品を開くと使えます") };
        let modeling = self.stage == Stage::Modeling;
        let no = |bad: bool, why| bad.then_some(why);
        match c {
            Undo | Redo => {
                let (undo, redo) =
                    if modeling { (o.snap.state.parent.is_some(), !o.snap.project.redo.is_empty()) } else { self.world_can_step() };
                if c == Undo { no(!undo, "これより前はありません") } else { no(!redo, "やり直すものはありません") }
            }
            History => no(!modeling && self.studio.loaded.is_none(), "世界を開くと使えます"),
            Effects => no(modeling || self.studio.loaded.is_none(), "「世界」で世界を開いてください"),
            Measure => no(self.measured().is_none(), "3D ビューでモデルを選んでください"),
            Remove if modeling => no(o.selected.is_none(), "先に、外すものを選んでください"),
            Remove => no(self.picked().is_none(), "先に、外すものを選んでください"),
            Ortho | Wire | Grid => no(!modeling, "「造形」で使えます"),
            Still if self.shot().is_none() => Some("「世界」でカメラを置くと使えます"),
            Still => no(!self.studio.can_print() || self.production_pending, "再生を止め、保存・生成の完了を待ってください"),
            Movie => self.movie_blocked(),
            Play => no(if modeling { o.duration() } else { self.world_duration() } <= 0.0, "動きを記録すると使えます"),
            Window => self.window_blocked(),
            Views => no(!modeling || self.measured().is_none(), "「造形」でモデルを選ぶと使えます"),
            Final => no(!modeling || o.node().and_then(|n| o.current(n)).is_none(), "「造形」でモデルを選ぶと使えます"),
            _ => None,
        }
    }

    /// 切り替えの操作が、いま入っているか。
    fn on(&self, c: Cmd) -> bool {
        let here = self.open.is_some() && !self.home;
        match c {
            Cmd::Modeling => here && self.stage == Stage::Modeling,
            Cmd::World => here && self.stage == Stage::World,
            Cmd::Cinema => here && self.stage == Stage::Cinema,
            Cmd::Ortho => self.view.camera.ortho,
            Cmd::Wire => self.view.wireframe,
            Cmd::Grid => self.view.grid,
            Cmd::Bottom => self.bottom,
            Cmd::MoveTool => self.view.mode == Mode::Move,
            _ => false,
        }
    }

    /// 操作を 1 つ実行する。使えないときは理由を知らせるだけ。
    pub fn run(&mut self, ctx: &egui::Context, c: Cmd) {
        if let Some(why) = self.blocked(c) {
            self.say(format!("{}: {why}", entry(c).name), WARN);
            return;
        }
        // 作品への操作は、結果が見えるように設定を閉じてから行う
        if !matches!(c, Cmd::Palette | Cmd::Phone | Cmd::Quit) {
            self.page = None;
        }
        match c {
            Cmd::New => self.new_name = Some(String::new()),
            Cmd::Sample => self.start_sample(ctx),
            Cmd::OpenFolder => self.pick(ctx, || rfd::FileDialog::new().pick_folder().map(Msg::OpenFolder)),
            Cmd::Import => {
                self.pick(ctx, || rfd::FileDialog::new().add_filter("3D モデル", &["glb", "blend"]).pick_file().map(Msg::Import))
            }
            Cmd::Views => {
                let Some(o) = self.open.as_ref() else { return };
                let Some((_, rev)) = self.measured() else { return };
                let (store, id, number, wire) = (o.store.clone(), rev.id.clone(), rev.number, self.view.wireframe);
                self.say(format!("r{number} を正面・右・上・斜めから描いています"), ACCENT);
                self.background(ctx, move |k| {
                    Msg::Done(k.preview_views(&store, &id, 512, wire).map(|(v, _)| {
                        let file = v["path"].as_str().expect("保存した場所");
                        let opened = k.show_file(&store, file).is_ok();
                        format!("r{number} の4方向を {file} に保存しました{}", if opened { "" } else { " (フォルダを開けませんでした)" })
                    }))
                });
            }
            Cmd::Export => {
                let file = format!("scene-{}.glb", kai_core::time::now().replace(':', ""));
                if let Some(v) = self.act("書き出し", |k, s, _| k.export_scene(s, &file)) {
                    self.say(format!("作品のフォルダの {} に書き出しました", v["path"].as_str().unwrap_or("")), GOOD);
                    for w in v["warnings"].as_array().into_iter().flatten().take(3) {
                        self.say(w.as_str().unwrap_or("").to_string(), WARN);
                    }
                }
            }
            Cmd::Home => self.go_home(ctx),
            Cmd::ShowWork => drop(self.act("フォルダを開く", |k, s, _| k.show_file(s, "project.json"))),
            Cmd::Settings => self.page = Some(Page::General),
            Cmd::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Cmd::Undo if self.stage == Stage::Modeling => drop(self.act("元に戻す", |k, s, e| k.undo(s, e.base_generation))),
            Cmd::Undo => self.world_undo(),
            Cmd::Redo if self.stage == Stage::Modeling => drop(self.act("やり直す", |k, s, e| k.redo(s, e.base_generation))),
            Cmd::Redo => self.world_redo(),
            Cmd::History | Cmd::Measure => {
                use crate::panels::Tab;
                self.tab = if c == Cmd::History { Tab::History } else { Tab::Measure };
                self.bottom = true;
            }
            Cmd::Remove => self.remove_selected(),
            Cmd::Palette => self.palette = Some(Palette::default()),
            Cmd::Modeling => self.stage = Stage::Modeling,
            Cmd::World => self.stage = Stage::World,
            Cmd::Cinema => self.stage = Stage::Cinema,
            Cmd::Fit => self.view.fit = true,
            Cmd::Front => self.view.look(0.0, 0.0),
            Cmd::Right => self.view.look(90.0, 0.0),
            Cmd::Top => self.view.look(0.0, 89.0),
            Cmd::Ortho => self.view.camera.ortho ^= true,
            Cmd::Wire => self.view.wireframe ^= true,
            Cmd::Grid => {
                self.view.grid ^= true;
                self.prefs.grid = self.view.grid;
                self.keep_prefs();
            }
            Cmd::Bottom => self.bottom ^= true,
            Cmd::MoveTool => self.view.mode = if self.view.mode == Mode::Move { Mode::Select } else { Mode::Move },
            Cmd::AddBox => self.add_primitive(Primitive::Box { size: [1.0; 3] }),
            Cmd::AddSphere => self.add_primitive(Primitive::Sphere { radius: 0.5, segments: 48 }),
            Cmd::AddCylinder => self.add_primitive(Primitive::Cylinder { radius: 0.5, height: 1.0, segments: 48 }),
            Cmd::AddPlane => self.add_primitive(Primitive::Plane { size: [4.0, 4.0] }),
            Cmd::Part => self.part_form = Some(Default::default()),
            Cmd::NewWorld => {
                self.stage = Stage::World;
                self.studio.new_name = Some(String::new());
            }
            Cmd::Effects => {
                use crate::motion::EffectsTab;
                self.studio.effects =
                    Some(if matches!(self.studio.pick, Pick::Node(_)) { EffectsTab::Contact } else { EffectsTab::Weather });
            }
            Cmd::Still => self.take_still(ctx),
            Cmd::Movie => self.make_movie(),
            Cmd::Play => match (self.stage, &mut self.open) {
                (Stage::Modeling, Some(o)) => o.playing ^= true,
                _ => self.studio.playing ^= true,
            },
            Cmd::Final => self.decide(true),
            Cmd::Phone => self.open_phone(ctx),
            Cmd::Window => self.show_world(ctx),
            Cmd::Reply => self.reply = Some(String::new()),
            Cmd::Keys => self.page = Some(Page::Keys),
            Cmd::Ai => self.page = Some(Page::Ai),
            Cmd::Diagnose => self.page = Some(Page::Diagnose),
            Cmd::About => self.page = Some(Page::General),
        }
    }

    /// 選ぶ窓は別のスレッドで出し、選んだものだけを受け取る。
    fn pick(&self, ctx: &egui::Context, choose: impl FnOnce() -> Option<Msg> + Send + 'static) {
        self.background(ctx, move |_| choose().unwrap_or(Msg::Nothing));
    }

    /// 世界で選んでいる、外せるもの。
    pub fn picked(&self) -> Option<String> {
        self.studio.loaded.as_ref()?;
        match &self.studio.pick {
            Pick::Node(id) | Pick::Road(id) | Pick::Scatter(id) | Pick::Light(id) | Pick::Camera(id) => Some(id.clone()),
            _ => None,
        }
    }

    fn remove_selected(&mut self) {
        if self.stage != Stage::Modeling {
            if let Some(id) = self.picked() {
                self.world_ops("世界から外す", vec![WorldOp::Remove { id }]);
                self.studio.pick = Pick::Sky;
                self.say("世界から外しました。「元に戻す」(Ctrl+Z) で戻せます", ACCENT);
            }
            return;
        }
        let Some(id) = self.open.as_ref().and_then(|o| o.selected.clone()) else { return };
        if self.act("シーンから外す", |k, s, e| k.remove_node(s, e, &id)).is_some() {
            self.say("シーンから外しました。モデルと版は残っています。「元に戻す」(Ctrl+Z) で戻せます", ACCENT);
        }
        if let Some(o) = &mut self.open {
            o.selected = None;
            o.compare = None;
        }
    }

    pub fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let hit = LIST.iter().find(|e| {
            let Some((m, k)) = e.keys else { return false };
            // 字を打っている間は、欄の中の操作 (元に戻すなど) を優先する
            if typing && !matches!(e.cmd, Cmd::Palette | Cmd::Settings) {
                return false;
            }
            ctx.input_mut(|i| {
                let bare = i.modifiers.is_none();
                (m.ctrl || bare) && i.consume_key(m, k)
            })
        });
        if let Some(e) = hit {
            // 押しても何も起きない所で、間違えて押したキーのたびに知らせない
            if self.blocked(e.cmd).is_none() {
                self.run(ctx, e.cmd);
            }
        }
    }

    /// 一覧の 1 つを、名前・キー・使えない理由の付いたボタンで出す。
    pub fn entry_button(&mut self, ui: &mut egui::Ui, e: &Entry) {
        let why = self.blocked(e.cmd);
        let mut b = egui::Button::new(e.name).selected(self.on(e.cmd));
        if e.keys.is_some() {
            b = b.shortcut_text(e.key_text());
        }
        if ui.add_enabled(why.is_none(), b).on_disabled_hover_text(why.unwrap_or("")).clicked() {
            ui.close();
            self.run(&ui.ctx().clone(), e.cmd);
        }
    }

    pub fn menus(&mut self, ui: &mut egui::Ui) {
        for (menu, name) in MENUS {
            ui.menu_button(name, |ui| {
                ui.set_min_width(250.0);
                for e in LIST.iter().filter(|e| e.menu == menu) {
                    if e.split {
                        ui.separator();
                    }
                    self.entry_button(ui, e);
                }
            });
        }
    }

    pub fn palette_window(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.palette.take() else { return };
        let (up, down, enter, esc) = ctx.input_mut(|i| {
            (i.consume_key(N, Key::ArrowUp), i.consume_key(N, Key::ArrowDown), i.consume_key(N, Key::Enter), i.consume_key(N, Key::Escape))
        });
        let mut go = None;
        let shown = egui::Window::new("操作を探す")
            .title_bar(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, [0.0, 84.0])
            .fixed_size([460.0, 380.0])
            .show(ctx, |ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut p.text)
                        .hint_text("操作の名前 (例: 元に戻す、取り込む、カメラ)")
                        .desired_width(f32::INFINITY)
                        .margin(egui::vec2(10.0, 8.0)),
                );
                r.request_focus();
                if r.changed() {
                    p.at = 0;
                }
                let mut found: Vec<&Entry> = LIST.iter().filter(|e| e.cmd != Cmd::Palette && e.matches(&p.text)).collect();
                // 使えるものを先に出す
                found.sort_by_key(|e| self.blocked(e.cmd).is_some());
                let last = found.len().saturating_sub(1);
                p.at = if up { p.at.saturating_sub(1) } else { (p.at + usize::from(down)).min(last) };
                ui.add_space(4.0);
                if found.is_empty() {
                    ui.label(RichText::new("見つかりません。別の言葉で試してください").color(MUTED));
                }
                egui::ScrollArea::vertical().max_height(310.0).auto_shrink(false).show(ui, |ui| {
                    for (i, e) in found.iter().enumerate() {
                        let why = self.blocked(e.cmd);
                        let text = RichText::new(e.name);
                        let b = egui::Button::new(if why.is_some() { text.color(MUTED) } else { text })
                            .selected(i == p.at)
                            .frame_when_inactive(i == p.at)
                            .min_size(egui::vec2(ui.available_width(), 26.0))
                            .shortcut_text(why.map_or_else(|| e.key_text(), Into::into));
                        let r = ui.add(b);
                        if i == p.at && (up || down) {
                            r.scroll_to_me(None);
                        }
                        if r.clicked() || (enter && i == p.at) {
                            go = Some(e.cmd);
                        }
                    }
                });
            });
        let outside = p.shown && shown.is_some_and(|w| w.response.clicked_elsewhere());
        p.shown = true;
        match go {
            Some(c) => {
                // 入力欄の選択を外してから動かす。残すと、次のショートカットが文字の入力として扱われる
                ctx.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
                self.run(ctx, c);
            }
            None if !esc && !outside => self.palette = Some(p),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_listed_once_and_no_two_share_a_key() {
        for (i, a) in LIST.iter().enumerate() {
            for b in &LIST[i + 1..] {
                assert!(a.cmd != b.cmd && a.name != b.name, "{} が 2 つあります", a.name);
                assert!(a.keys.is_none() || a.keys != b.keys, "{} と {} のキーが同じです", a.name, b.name);
            }
        }
        // 前からあるキーは変えない
        for (c, k) in [(Cmd::Undo, "Ctrl+Z"), (Cmd::Redo, "Ctrl+Y"), (Cmd::Fit, "F"), (Cmd::Wire, "W"), (Cmd::MoveTool, "G")] {
            assert_eq!(entry(c).key_text(), k);
        }
        assert_eq!([Cmd::Front, Cmd::Right, Cmd::Top].map(|c| entry(c).key_text()), ["1", "3", "7"]);
    }

    #[test]
    fn commands_are_found_by_other_words() {
        let find = |t: &str| LIST.iter().filter(|e| e.matches(t)).map(|e| e.cmd).collect::<Vec<_>>();
        assert_eq!(find("UNDO"), [Cmd::Undo]);
        assert_eq!(find("読み込む glb"), [Cmd::Import]);
        assert!(find("スマホ").contains(&Cmd::Phone) && find("").len() == LIST.len());
    }
}
