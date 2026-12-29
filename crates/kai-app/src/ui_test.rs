//! 本物の画面のコードに、キーとマウスのイベントを流して確かめる。描画に GPU を使う。
use crate::app::App;
use eframe::egui::{Key, Modifiers, Pos2, accesskit::Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use kai_core::Kai;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

type Ui = Harness<'static, App>;

/// Windows の Ctrl は、この 2 つが一緒に立つ
const CTRL: Modifiers = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };

/// 試験の全部で使う 1 つの GPU。設定は本物の画面と同じ。
/// 試験ごとに開くと、十数個を同時に開け閉めすることになり、ドライバーの中で止まることがある。
static GPU: LazyLock<eframe::egui_wgpu::WgpuSetupExisting> = LazyLock::new(|| {
    use eframe::egui_wgpu::{RendererOptions, WgpuSetup, WgpuSetupCreateNew, WgpuSetupExisting};
    let mut setup = WgpuSetup::CreateNew(WgpuSetupCreateNew::without_display_handle());
    crate::use_gpu(&mut setup);
    let s = egui_kittest::wgpu::create_render_state(setup, RendererOptions::PREDICTABLE);
    let instance = eframe::wgpu::Instance::new(eframe::wgpu::InstanceDescriptor::new_without_display_handle());
    WgpuSetupExisting { instance, adapter: s.adapter, device: s.device, queue: s.queue }
});

fn open(ws: &Path) -> Ui {
    open_with(Kai::new(ws.into(), "ui"), ws)
}

/// 動画も描ける界で開く。
fn open_drawing(ws: &Path) -> Ui {
    open_with(Kai::new(ws.into(), "ui").with_renderer(std::sync::Arc::new(kai_render::Headless::default())), ws)
}

fn open_with(kai: Kai, ws: &Path) -> Ui {
    start(kai, Some(ws.join("画面")))
}

fn start(kai: Kai, path: Option<std::path::PathBuf>) -> Ui {
    let setup = eframe::egui_wgpu::WgpuSetup::Existing(GPU.clone());
    let mut h = Harness::builder().with_size([1400.0, 1000.0]).wgpu_setup(setup).build_eframe(move |cc| App::new(cc, kai, path).unwrap());
    settle(&mut h);
    h
}

/// 裏の見張りの知らせが届くまで、実際の時間を進めながら描く。
fn settle(h: &mut Ui) {
    for _ in 0..12 {
        h.run_steps(2);
        std::thread::sleep(Duration::from_millis(60));
    }
}

fn click(h: &mut Ui, label: &str) {
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap().click();
    settle(h);
}

/// 長い欄の下にあるボタンは、人と同じように、見える所まで送ってから押す。
fn reach(h: &mut Ui, label: &str) {
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap().scroll_to_me();
    settle(h);
    click(h, label);
}

fn field(h: &Ui, i: usize) -> Pos2 {
    h.query_all_by_role(Role::SpinButton).nth(i).expect("数値欄").rect().center()
}

fn drag(h: &mut Ui, from: Pos2, by: eframe::egui::Vec2) {
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    for i in 1..=8 {
        h.hover_at(from + by * (i as f32 / 8.0));
        h.run_steps(1);
    }
    h.drop_at(from + by);
    settle(h);
}

fn type_value(h: &mut Ui, i: usize, text: &str) {
    let at = field(h, i);
    h.hover_at(at);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(eframe::egui::Event::Text(text.into()));
    h.run_steps(1);
    h.key_press(Key::Enter);
    settle(h);
}

fn generation(h: &Ui) -> u64 {
    h.state().open.as_ref().unwrap().snap.project.generation
}
fn position(h: &Ui) -> [f32; 3] {
    h.state().open.as_ref().unwrap().snap.state.nodes[0].transform.translation
}

// Integrity: INV-002, INV-009
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_create_resize_move_undo_and_reopen() {
    let d = tempfile::tempdir().unwrap();
    Kai::new(d.path().into(), "cli").create_project("画面").unwrap();
    let mut h = open(d.path());

    click(&mut h, "箱");
    let o = h.state().open.as_ref().unwrap();
    assert_eq!((o.snap.state.nodes.len(), o.models.len()), (1, 1));

    // 位置・回転・拡大の 9 欄の次が、形状の寸法 X
    type_value(&mut h, 9, "2.5");
    assert_eq!(generation(&h), 2, "確定ボタンを押すまで保存しない");
    click(&mut h, "この寸法で新しい版を作る");
    let o = h.state().open.as_ref().unwrap();
    let rev = o.current(o.node().unwrap()).unwrap();
    assert_eq!((rev.number, rev.measurement.size), (2, [2.5, 1.0, 1.0]));

    // 数字の入力と、欄のドラッグ。どちらも 1 回の保存になる
    let g = generation(&h);
    type_value(&mut h, 2, "1.25");
    assert_eq!((position(&h), generation(&h)), ([0.0, 0.5, 1.25], g + 1));
    let at = field(&h, 0);
    drag(&mut h, at, vec2(60.0, 0.0));
    assert!(position(&h)[0] > 0.1, "{:?}", position(&h));
    assert_eq!(generation(&h), g + 2);

    // 視点の操作は作品を変えない
    let (yaw, dist) = (h.state().view.camera.yaw, h.state().view.camera.distance);
    drag(&mut h, Pos2::new(420.0, 700.0), vec2(80.0, 10.0));
    assert!((h.state().view.camera.yaw - yaw).abs() > 0.3);
    h.hover_at(Pos2::new(650.0, 500.0));
    h.event(eframe::egui::Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Line,
        source: eframe::egui::MouseWheelSource::Wheel,
        delta: vec2(0.0, 3.0),
        phase: eframe::egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    settle(&mut h);
    assert!(h.state().view.camera.distance < dist);
    assert_eq!(generation(&h), g + 2);

    // 3D ビューでモデルを掴んで動かす
    h.state_mut().view.fit = true;
    click(&mut h, "移動");
    let before = position(&h);
    let v = h.state().view.rect;
    drag(&mut h, v.center(), vec2(90.0, 0.0));
    let after = position(&h);
    assert!((after[0] - before[0]).hypot(after[2] - before[2]) > 0.05, "{before:?} → {after:?}");
    assert!((after[1] - before[1]).abs() < 1e-4, "水平に動く");
    assert_eq!(generation(&h), g + 3);
    click(&mut h, "元に戻す");
    assert_eq!(position(&h), before);

    // 別のプロセスの編集が、開いたままの画面に届く
    let ai = Kai::new(d.path().into(), "mcp");
    let args = serde_json::json!({"project": "画面", "name": "AI の球", "primitive": {"shape": "sphere", "radius": 0.5}});
    kai_core::tools::call(&ai, "mesh_create_primitive", args).unwrap();
    settle(&mut h);
    assert_eq!(h.state().open.as_ref().unwrap().models.len(), 3);

    let image = h.render().unwrap();
    if let Some(p) = std::env::var_os("KAI_UI_SHOT") {
        image.save(p).unwrap();
    }
    let state = h.state().open.as_ref().unwrap().snap.state.clone();
    drop(h);
    assert_eq!(open(d.path()).state().open.as_ref().unwrap().snap.state, state);
}

// Integrity: INV-003
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_does_not_overwrite_an_edit_that_arrived_while_typing_or_dragging() {
    let d = tempfile::tempdir().unwrap();
    Kai::new(d.path().into(), "cli").create_project("画面").unwrap();
    let mut h = open(d.path());
    click(&mut h, "箱");
    let ai = Kai::new(d.path().into(), "mcp");
    let store = ai.open_project("画面").unwrap();
    let move_to = |x: f32| {
        let n = store.load().unwrap().state.nodes[0].clone();
        let t = kai_core::geom::Transform { translation: [x, 0.5, 0.0], ..n.transform };
        let p = kai_core::service::NodePatch { transform: Some(t), name: Some(format!("AI {x}")), ..Default::default() };
        ai.update_node(&store, &kai_core::Edit { origin: "mcp".into(), ..Default::default() }, &n.id, p).unwrap();
    };
    let saved = || (store.load().unwrap().state.nodes[0].transform.translation[0], store.load().unwrap().state.nodes[0].name.clone());

    // 数値を打っている途中
    let at = field(&h, 0);
    h.hover_at(at);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(2);
    h.event(eframe::egui::Event::Text("9".into()));
    h.run_steps(2);
    move_to(3.0);
    settle(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(saved(), (3.0, "AI 3".into()));

    // 名前を打っている途中
    let name = h.query_all_by_role(Role::TextInput).next().expect("名前の欄").rect().center();
    h.hover_at(name);
    h.drag_at(name);
    h.run_steps(1);
    h.drop_at(name);
    h.run_steps(2);
    h.event(eframe::egui::Event::Text("人の名前".into()));
    h.run_steps(2);
    move_to(4.0);
    settle(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(saved(), (4.0, "AI 4".into()));

    // 3D ビューで掴んでいる途中
    h.state_mut().view.fit = true;
    click(&mut h, "移動");
    let c = h.state().view.rect.center();
    h.hover_at(c);
    h.run_steps(1);
    h.drag_at(c);
    h.run_steps(1);
    h.hover_at(c + vec2(60.0, 0.0));
    h.run_steps(2);
    assert!(h.state().open.as_ref().unwrap().draft.is_some(), "掴めていません");
    move_to(5.0);
    settle(&mut h);
    h.hover_at(c + vec2(90.0, 0.0));
    h.run_steps(1);
    h.drop_at(c + vec2(90.0, 0.0));
    settle(&mut h);
    assert_eq!(saved(), (5.0, "AI 5".into()));
    assert_eq!(position(&h)[0], 5.0);
}

/// KAI_UI_SHOTS にフォルダを指定すると、文書用の画面を撮る。
fn shoot(h: &mut Ui, name: &str) {
    let image = h.render().unwrap();
    if let Some(d) = std::env::var_os("KAI_UI_SHOTS") {
        image.save(Path::new(&d).join(name)).unwrap();
    }
}

fn wait_jobs(h: &mut Ui) {
    for _ in 0..80 {
        settle(h);
        let o = h.state().open.as_ref().unwrap();
        if !o.jobs.is_empty()
            && o.jobs.iter().all(|j| j.status.is_done())
            && o.snap.state.assets.iter().all(|a| o.models.contains_key(&a.current))
        {
            return;
        }
    }
    panic!("処理が終わりません");
}

// Integrity: INV-009
#[test]
#[ignore = "e2e: 実物の Blender・SolidCraft・GPU が要る"]
fn e2e_ui_compares_versions_and_makes_parts_with_either_engine() {
    use kai_core::service::{GenerateParams, JobOptions};
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "mcp");
    let store = kai.create_project("画面").unwrap();
    let base = serde_json::json!({"project": "画面", "name": "展示台", "primitive": {"shape": "box", "size": [7, 0.1, 4]}, "location": [0, -0.05, 0],
        "material": {"name": "コンクリート", "base_color": [0.32, 0.32, 0.33, 1], "roughness": 0.9}});
    kai_core::tools::call(&kai, "mesh_create_primitive", base).unwrap();
    let car: serde_json::Value = serde_json::from_str(include_str!("../../../fixtures/screens/car.json")).unwrap();
    let make = |v: &serde_json::Value, asset: Option<&str>| {
        let mut p: GenerateParams = serde_json::from_value(v.clone()).unwrap();
        p.asset_id = asset.map(String::from);
        let j = kai.generate(&store, p, JobOptions::default()).unwrap();
        kai.wait_job(&store, &j.id, Duration::from_secs(60)).unwrap().result.unwrap()
    };
    let one = make(&car["first"], None);
    make(&car["second"], one["asset_id"].as_str());

    let mut h = open(d.path());
    click(&mut h, "小型車");
    let place = h.state().view.rect;
    drag(&mut h, place.center(), vec2(-40.0, 0.0));
    let o = h.state().open.as_ref().unwrap();
    assert_eq!(o.current(o.node().unwrap()).unwrap().number, 2);
    shoot(&mut h, "main.png");
    click(&mut h, "比べる");
    settle(&mut h);
    let o = h.state().open.as_ref().unwrap();
    assert!(o.compare.is_some() && o.models.len() == 3);
    shoot(&mut h, "compare.png");
    click(&mut h, "比較を終える");

    click(&mut h, "部品を作る…");
    click(&mut h, "SolidCraft");
    shoot(&mut h, "part-dialog.png");
    click(&mut h, "作る");
    wait_jobs(&mut h);
    let o = h.state().open.as_ref().unwrap();
    let made = o.snap.state.nodes.last().unwrap();
    let rev = o.current(made).unwrap();
    assert_eq!((made.name.as_str(), rev.provenance.engine.as_str()), ("部品", "solidcraft"));
    assert!(rev.solid.is_some() && rev.status == kai_core::geom::CheckStatus::Pass, "{:?}", rev.checks);
}

/// 決まった答えを返す預かり先。通信はしない。
#[derive(Default)]
struct Canned {
    config: std::sync::Mutex<Option<kai_core::relay::Config>>,
    sent: std::sync::Mutex<Vec<String>>,
    /// 棚に並んでいるもの
    shelf: std::sync::Mutex<Vec<serde_json::Value>>,
    /// スマホからの依頼
    asks: std::sync::Mutex<Vec<serde_json::Value>>,
}
impl kai_core::relay::Link for Canned {
    fn send(&self, _: &str, r: &kai_core::relay::Request) -> kai_core::Result<(u16, Vec<u8>)> {
        self.sent.lock().unwrap().push(format!("{} {}", r.method, r.path));
        let id = "0".repeat(32);
        let v = match (r.method, r.path) {
            ("GET", "/api/pc/state") => {
                serde_json::json!({"replies": 0, "shelf": *self.shelf.lock().unwrap(), "shelf_ready": true, "window": true, "asks": *self.asks.lock().unwrap(),
                "reviews": [{"id": format!("shr_{id}"), "title": "試作車 r1・r3", "size": 1, "expires": 1_799_000_000_000u64, "state": "ready"}],
                "devices": [{"id": format!("dev_{id}"), "name": "iPhone", "created": 1_798_400_000_000u64, "seen": 1_798_400_000_000u64}]})
            }
            ("GET", _) => serde_json::json!({"replies": [], "next": 0}),
            _ => serde_json::json!({}),
        };
        Ok((200, v.to_string().into_bytes()))
    }
    fn load(&self) -> kai_core::Result<Option<kai_core::relay::Config>> {
        Ok(self.config.lock().unwrap().clone())
    }
    fn save(&self, c: Option<&kai_core::relay::Config>) -> kai_core::Result<()> {
        *self.config.lock().unwrap() = c.cloned();
        Ok(())
    }
}

// Integrity: INV-010
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_phone_window_sets_up_and_asks_before_removing() {
    let d = tempfile::tempdir().unwrap();
    Kai::new(d.path().into(), "cli").create_project("画面").unwrap();
    let link = std::sync::Arc::new(Canned::default());
    let mut h = open_with(Kai::new(d.path().into(), "ui").with_link(link.clone()), d.path());
    let sent = |what: &str| link.sent.lock().unwrap().iter().filter(|s| s.starts_with(what)).count();

    // 設定するまで、開いて眺めても通信しない
    click(&mut h, "スマホへ送る");
    assert!(h.query_by_label("未設定です。設定するまで、界は通信しません。").is_some());
    assert!(link.sent.lock().unwrap().is_empty());

    let at = h.query_all_by_role(Role::TextInput).last().expect("宛先の欄").rect().center();
    h.hover_at(at);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(2);
    h.event(eframe::egui::Event::Text("https://kai-review.example.workers.dev".into()));
    h.run_steps(2);
    click(&mut h, "設定する");
    assert!(link.config.lock().unwrap().as_ref().is_some_and(|c| !c.allow_ai), "許可は切から始まる");
    h.get_by_role_and_label(Role::CheckBox, "AI からの送信を許す").click();
    settle(&mut h);
    assert!(link.config.lock().unwrap().as_ref().unwrap().allow_ai);

    click(&mut h, "登録コードを出す");
    click(&mut h, "一覧を読み直す");
    assert_eq!((sent("PUT /api/pc/code"), sent("GET /api/pc/state")), (1, 1));
    shoot(&mut h, "phone-window.png");

    // 取り消しと端末の解除は、1 度聞き返す
    click(&mut h, "外す");
    assert_eq!(sent("DELETE"), 0);
    click(&mut h, "本当に外す");
    assert_eq!(sent("DELETE /api/pc/devices/dev_"), 1);
    click(&mut h, "この PC の設定を消す");
    click(&mut h, "本当にこの PC の設定を消す");
    assert!(link.config.lock().unwrap().is_none());
}

// Integrity: INV-021
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_shows_requests_from_the_phone_and_a_person_can_turn_them_off() {
    let d = tempfile::tempdir().unwrap();
    Kai::new(d.path().into(), "cli").create_project("画面").unwrap();
    let link = std::sync::Arc::new(Canned::default());
    let ask = |n: u32, state: &str, place: &str| {
        serde_json::json!({"id": format!("ask_{n:032x}"), "about": {"project": "雪山の道路", "model": "峠", "place": place}, "shape": "tall",
            "quality": "high", "state": state, "reason": if state == "failed" { "changed" } else { "" }, "created": 1_798_400_000_000u64, "changed": 1_798_400_000_000u64})
    };
    *link.asks.lock().unwrap() =
        vec![ask(4, "waiting", "谷"), ask(3, "taken", "入口"), ask(2, "failed", "見晴らし"), ask(1, "done", "入口")];
    let kai = Kai::new(d.path().into(), "ui").with_link(link.clone());
    kai.relay_setup("https://kai-review.example.workers.dev").unwrap();
    let mut h = open_with(kai, d.path());
    click(&mut h, "スマホへ送る");
    let accepts = || link.config.lock().unwrap().as_ref().unwrap().accept_asks;
    assert!(accepts(), "受け取りは入から始まる");
    click(&mut h, "一覧を読み直す");
    for label in ["待機", "実行中", "失敗", "完了", "峠・谷", "峠・見晴らし", "窓に出した後に、世界が変わりました"]
    {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    shoot(&mut h, "phone-asks-window.png");
    h.get_by_role_and_label(Role::CheckBox, "スマホからの依頼を受け取る").click();
    settle(&mut h);
    assert!(!accepts());
    // 切にしたことは、すぐ預かり先へ伝わる
    assert!(link.sent.lock().unwrap().iter().any(|s| s == "POST /api/pc/asks/poll"));
}

/// 書き出しと表紙のための、絵を描かない描画
struct Blank;
impl kai_core::PreviewRenderer for Blank {
    fn four_views(&self, model: &kai_core::geom::Model, _: u32, _: [[f32; 2]; 4], _: bool) -> kai_core::Result<Vec<u8>> {
        // ファイルやエクスプローラーを開かずに、実際に描画に渡った版の幅を確認する。
        let width = kai_core::geom::measure::measure(model).size[0];
        Err(kai_core::KaiError::new("interrupted", format!("四方向の描画を試験で中断　幅 {width}")))
    }
    fn render_world(&self, _: &kai_core::world::WorldRequest) -> kai_core::Result<kai_core::world::WorldImage> {
        unreachable!()
    }
    fn render(&self, _: &kai_core::PreviewRequest) -> kai_core::Result<Vec<u8>> {
        Ok(vec![1])
    }
    fn shader(&self) -> &'static str {
        ""
    }
    fn panorama(&self, r: &kai_core::window::PanoramaRequest) -> kai_core::Result<Vec<kai_core::window::Panorama>> {
        Ok(r.views.iter().map(|_| kai_core::window::Panorama { faces: vec![vec![255]; 6], flat: vec![255] }).collect())
    }
}

// Integrity: INV-018
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_puts_a_world_in_the_window_only_when_asked() {
    let d = tempfile::tempdir().unwrap();
    let link = std::sync::Arc::new(Canned::default());
    let kai = Kai::new(d.path().into(), "ui").with_link(link.clone()).with_renderer(std::sync::Arc::new(Blank));
    let store = kai.create_project("画面").unwrap();
    let id = kai.create_world(&store, &Default::default(), "峠").unwrap().world_id;
    kai.relay_setup("https://kai-review.example.workers.dev").unwrap();
    let mut h = open_with(kai.clone(), d.path());
    let sent = |what: &str| link.sent.lock().unwrap().iter().filter(|s| s.starts_with(what)).count();

    click(&mut h, "世界");
    wait_world(&mut h);
    click(&mut h, "撮影");
    // 立つ場所が無ければ、理由を出し、押しても操作の一覧から選んでも送らない
    let why = "先に「撮影」で、立つ場所へカメラを置いてください";
    assert!(h.query_by_label(why).is_some());
    assert_eq!(h.state().blocked(crate::commands::Cmd::Window), Some(why));
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, crate::commands::Cmd::Window);
    settle(&mut h);
    click(&mut h, "スマホの窓に出す");
    assert_eq!(sent("PUT"), 0);
    click(&mut h, "いまの視点にカメラを置く");
    wait_world(&mut h);
    assert_eq!(sent("PUT"), 0);
    click(&mut h, "スマホの窓に出す");
    assert_eq!((sent("PUT /api/pc/shelf/shf_"), sent("POST /api/pc/shelf/shf_")), (3, 1), "説明・中身・表紙、最後に確定");

    // 出した後に世界が変われば知らせ、外すときは 1 度聞き返す
    let project = store.load().unwrap().project;
    *link.shelf.lock().unwrap() =
        vec![serde_json::json!({"id": format!("shf_{}", "0".repeat(32)), "size": 1, "created": 1_798_400_000_000u64, "group": "",
        "item": kai_core::relay::shelf_item(&project.id, &id), "seq": project.worlds[0].generation - 1,
        "about": {"kind": "world", "project": "画面", "model": "峠", "places": ["カメラ 1"]}})];
    click(&mut h, "スマホへ送る");
    click(&mut h, "一覧を読み直す");
    assert!(h.query_by_label("世界「峠」").is_some() && h.query_by_label("出した後に、世界が変わっています").is_some());
    click(&mut h, "棚から外す");
    assert_eq!(sent("DELETE"), 0);
    click(&mut h, "本当に棚から外す");
    assert_eq!(sent("DELETE /api/pc/shelf/shf_"), 1);
}

// Integrity: INV-015
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_decides_the_final_and_sends_it_only_when_asked() {
    let d = tempfile::tempdir().unwrap();
    Kai::new(d.path().into(), "cli").create_project("画面").unwrap();
    let link = std::sync::Arc::new(Canned::default());
    let kai = Kai::new(d.path().into(), "ui").with_link(link.clone()).with_renderer(std::sync::Arc::new(Blank));
    kai.relay_setup("https://kai-review.example.workers.dev").unwrap();
    let mut h = open_with(kai.clone(), d.path());
    let sent = |what: &str| link.sent.lock().unwrap().iter().filter(|s| s.starts_with(what)).count();

    click(&mut h, "箱");
    let o = h.state().open.as_ref().unwrap();
    let (store, asset) = (o.store.clone(), o.snap.state.assets[0].clone());
    let project = o.snap.project.id.clone();
    assert!(h.query_by_label("まだ決めていません").is_some());
    reach(&mut h, "この版を決定版にする");
    assert_eq!(store.last_final(&asset.id).unwrap().unwrap().revision_id.as_ref(), Some(&asset.current));
    assert!(h.query_by_label("決定版は r1").is_some());

    // 書き出すまで送れず、書き出しても、押すまで送らない
    reach(&mut h, "棚へ送る");
    let p = serde_json::from_value(serde_json::json!({"revision_ids": [asset.current], "frames": 0})).unwrap();
    kai.export_review(&store, p, Default::default()).unwrap();
    settle(&mut h);
    assert_eq!(sent("PUT"), 0);
    reach(&mut h, "棚へ送る");
    assert_eq!((sent("PUT /api/pc/shelf/shf_"), sent("POST /api/pc/shelf/shf_")), (3, 1), "説明・中身・表紙、最後に確定");

    // 棚の版が今の決定版と違えば知らせ、外すときは 1 度聞き返す
    let id = format!("shf_{}", "0".repeat(32));
    *link.shelf.lock().unwrap() = vec![serde_json::json!({"id": id, "item": kai_core::relay::shelf_item(&project, &asset.id), "size": 1,
        "created": 1_798_400_000_000u64, "group": "", "about": {"project": "画面", "model": "箱", "number": 9}})];
    click(&mut h, "一覧を読み直す");
    assert!(h.query_by_label("いまの決定版は r1").is_some());
    shoot(&mut h, "phone-shelf-window.png");
    click(&mut h, "棚から外す");
    assert_eq!(sent("DELETE"), 0);
    click(&mut h, "本当に棚から外す");
    assert_eq!(sent("DELETE /api/pc/shelf/shf_"), 1);
    reach(&mut h, "決定版を外す");
    assert_eq!(store.last_final(&asset.id).unwrap().unwrap().revision_id, None);
}

/// 欄が増えても、画面が小さくても、ホイールで送れば一番下のボタンまで届いて押せる。
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_phone_window_scrolls_to_its_last_button_on_a_small_screen() {
    let d = tempfile::tempdir().unwrap();
    Kai::new(d.path().into(), "cli").create_project("画面").unwrap();
    let link = std::sync::Arc::new(Canned::default());
    *link.shelf.lock().unwrap() = (0..20)
        .map(|i| {
            serde_json::json!({"id": format!("shf_{i:032}"), "item": "", "size": 1, "created": 1_798_400_000_000u64, "group": "",
                "about": {"project": "画面", "model": format!("モデル {i}"), "number": 1}})
        })
        .collect();
    let kai = Kai::new(d.path().into(), "ui").with_link(link.clone());
    kai.relay_setup("https://kai-review.example.workers.dev").unwrap();
    let mut h = open_with(kai, d.path());
    let small = vec2(900.0, 480.0);
    h.set_size(small);
    settle(&mut h);
    click(&mut h, "スマホへ送る");
    click(&mut h, "一覧を読み直す");
    let last = |h: &Ui, label: &str| h.get_all_by_role_and_label(Role::Button, label).last().unwrap().rect();
    assert!(last(&h, "この PC の設定を消す").top() > small.y, "送る前は、画面の外にある");

    // 窓の中にポインターを置いて、下まで送る
    let inside = last(&h, "一覧を読み直す").center();
    h.hover_at(inside);
    for _ in 0..30 {
        h.event(eframe::egui::Event::MouseWheel {
            unit: eframe::egui::MouseWheelUnit::Line,
            source: eframe::egui::MouseWheelSource::Wheel,
            delta: vec2(0.0, -10.0),
            phase: eframe::egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(2);
    }
    settle(&mut h);
    // 決まった場所をマウスで押す。見えていなければ、ここで届かない
    for label in ["この PC の設定を消す", "本当にこの PC の設定を消す"] {
        let r = last(&h, label);
        assert!(r.top() > 0.0 && r.bottom() < small.y, "{label}: {r:?}");
        h.hover_at(r.center());
        h.run_steps(1);
        h.drag_at(r.center());
        h.run_steps(1);
        h.drop_at(r.center());
        settle(&mut h);
    }
    assert!(link.config.lock().unwrap().is_none());
}

/// UI テストは本物の窓を使わないので、コピーと貼り付けが Windows につながっているかを見られない。
/// 機能が外れると、ボタンは押せるのに何も起きなくなる。
#[test]
fn the_window_is_built_with_the_system_clipboard() {
    let line = include_str!("../../../Cargo.toml").lines().find(|l| l.starts_with("eframe = ")).unwrap();
    assert!(line.contains("\"clipboard\""), "{line}");
}

fn wait_world(h: &mut Ui) {
    for _ in 0..200 {
        h.run_steps(2);
        std::thread::sleep(Duration::from_millis(30));
        let s = &h.state().studio;
        if !s.busy && s.loaded.is_some() && s.draft.is_none() {
            h.run_steps(2);
            if !h.state().studio.busy {
                return;
            }
        }
    }
    panic!("世界の用意が終わりません");
}

// Integrity: INV-003, INV-009, INV-013
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_builds_a_world_and_brings_it_back() {
    use crate::world::Pick;
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "mcp");
    let store = kai.create_project("画面").unwrap();
    let call = |name: &str, v: serde_json::Value| kai_core::tools::call(&kai, name, v).unwrap().value;
    call(
        "mesh_create_primitive",
        serde_json::json!({"project": "画面", "name": "赤い箱", "primitive": {"shape": "box", "size": [2, 1, 4]}, "material": {"name": "赤", "base_color": [0.6, 0.03, 0.02, 1]}}),
    );
    let mut h = open(d.path());

    // 画面から世界を作る
    click(&mut h, "世界");
    click(&mut h, "新しい世界");
    let at = h.query_all_by_role(Role::TextInput).last().expect("名前の欄").rect().center();
    h.hover_at(at);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(2);
    h.event(eframe::egui::Event::Text("峠".into()));
    h.run_steps(2);
    click(&mut h, "作る");
    wait_world(&mut h);
    let id = h.state().studio.id.clone().unwrap();
    let saved = || kai.world(&store, &id).unwrap().1;
    assert!(saved().name == "峠" && saved().terrain.is_some() && saved().cameras.len() == 1);

    // 棚から置くと、版が固定されて地面に載る
    click(&mut h, "置く");
    wait_world(&mut h);
    let s = saved();
    let node = s.nodes[0].clone();
    let car = store.load().unwrap().state.assets[0].clone();
    assert_eq!(node.revision.as_ref(), Some(&car.current));
    assert!(matches!(&h.state().studio.pick, Pick::Node(n) if *n == node.id));
    let land = kai.land(&store, &s).unwrap();
    let [x, y, z] = node.transform.translation;
    assert!((y - 0.5 - land.ground.height(x, z)).abs() < 1e-3);

    // 3D ビューで掴んで、地形に沿って動かす
    h.state_mut().view.fit = true;
    h.run_steps(3);
    click(&mut h, "移動");
    let v = h.state().view.rect;
    drag(&mut h, v.center(), vec2(140.0, 0.0));
    wait_world(&mut h);
    let [x2, y2, z2] = saved().nodes[0].transform.translation;
    assert!((x2 - x).hypot(z2 - z) > 0.3, "動いていません");
    assert!((y2 - 0.5 - land.ground.height(x2, z2)).abs() < 2e-3, "地面から離れました");
    click(&mut h, "元に戻す");
    wait_world(&mut h);
    assert_eq!(saved().nodes[0].transform.translation, [x, y, z]);

    // 太陽の高度の欄。1 回の編集として保存され、途中では保存しない
    click(&mut h, "選択");
    h.get_by_role_and_label(Role::Button, "空と太陽").click();
    settle(&mut h);
    let g = kai.world(&store, &id).unwrap().0.generation;
    type_value(&mut h, 0, "12");
    wait_world(&mut h);
    assert_eq!((saved().environment.sun_elevation_deg, kai.world(&store, &id).unwrap().0.generation), (12.0, g + 1));

    // AI の編集が、開いたままの画面に届く。古い画面からの編集で消さない
    let g = kai.world(&store, &id).unwrap().0.generation;
    call(
        "world_edit",
        serde_json::json!({"project": "画面", "world_id": id, "base_generation": g, "operations": [{"op": "update", "node_id": node.id, "name": "AI が付けた名前"}]}),
    );
    settle(&mut h);
    wait_world(&mut h);
    assert_eq!(h.state().studio.loaded.as_ref().unwrap().state.nodes[0].name, "AI が付けた名前");

    // 撮影: いまの視点にカメラを置き、そこから見る
    click(&mut h, "撮影");
    click(&mut h, "いまの視点にカメラを置く");
    wait_world(&mut h);
    let s = saved();
    assert_eq!(s.cameras.len(), 2);
    let eye = h.state().view.camera.eye();
    assert!((glam::Vec3::from(s.cameras[1].transform.translation) - eye).length() < 1e-2);
    h.get_by_role_and_label(Role::CheckBox, "カメラから見る").click();
    settle(&mut h);
    assert_eq!(h.state().studio.through.as_ref(), Some(&s.cameras[1].id));

    // 造形に戻っても、造形の履歴は世界の編集で変わっていない
    click(&mut h, "造形");
    assert_eq!(h.state().open.as_ref().unwrap().snap.state.nodes.len(), 1);
    drop(h);
    // 閉じて開き直しても同じ世界
    let before = saved();
    let mut h = open(d.path());
    click(&mut h, "世界");
    wait_world(&mut h);
    assert_eq!(h.state().studio.loaded.as_ref().unwrap().state, before);
    assert!(h.state().studio.problems.is_empty(), "{:?}", h.state().studio.problems);
}

// Integrity: INV-009
#[test]
#[ignore = "e2e: 実物の Blender と GPU が要る"]
fn e2e_ui_shows_the_golden_world_in_each_stage() {
    use kai_core::service::{GenerateParams, JobOptions};
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "mcp");
    let store = kai.create_project("画面").unwrap();
    let call = |name: &str, v: serde_json::Value| kai_core::tools::call(&kai, name, v).unwrap().value;
    let car: serde_json::Value = serde_json::from_str(include_str!("../../../fixtures/screens/car.json")).unwrap();
    let mut p: GenerateParams = serde_json::from_value(car["first"].clone()).unwrap();
    p.asset_id = None;
    let j = kai.generate(&store, p, JobOptions::default()).unwrap();
    let made = kai.wait_job(&store, &j.id, Duration::from_secs(60)).unwrap().result.unwrap();
    let f: serde_json::Value = serde_json::from_str(include_str!("../../../fixtures/worlds/snow-road.json")).unwrap();
    let mut ids = std::collections::HashMap::from([("$car".to_string(), made["asset_id"].clone())]);
    for a in f["assets"].as_array().unwrap() {
        let mut v = a.clone();
        v["project"] = "画面".into();
        let key = format!("${}", v.as_object_mut().unwrap().remove("key").unwrap().as_str().unwrap());
        ids.insert(key, call("mesh_create_primitive", v)["asset_id"].clone());
    }
    let world = call("world_create", serde_json::json!({"project": "画面", "name": "雪山の道路"}))["world_id"].clone();
    let mut ops = f["operations"].clone();
    for o in ops.as_array_mut().unwrap() {
        if let Some(k) = o["asset_id"].as_str().map(String::from) {
            o["asset_id"] = ids[&k].clone();
        }
    }
    call("world_edit", serde_json::json!({"project": "画面", "world_id": world, "base_generation": 1, "operations": ops}));

    let mut h = open_drawing(d.path());
    click(&mut h, "世界");
    wait_world(&mut h);
    assert!(h.state().studio.problems.is_empty() && h.state().view.stats().visible > 300);
    h.get_all_by_role_and_label(Role::Button, "スポーツカー").next().unwrap().click();
    settle(&mut h);
    shoot(&mut h, "world.png");
    h.get_by_role_and_label(Role::Button, "空と太陽").click();
    settle(&mut h);
    shoot(&mut h, "world-sky.png");
    click(&mut h, "撮影");
    h.get_all_by_role_and_label(Role::Button, "後ろ姿と山").next().unwrap().click();
    settle(&mut h);
    h.get_by_role_and_label(Role::CheckBox, "カメラから見る").click();
    settle(&mut h);
    assert!(h.state().studio.through.is_some());
    // 回り込む動きを付け、途中の時刻を見る
    click(&mut h, "回り込む");
    h.state_mut().studio.moving.amount = -40.0;
    click(&mut h, "0.00 秒から動きを付ける");
    wait_world(&mut h);
    h.state_mut().bottom = true;
    h.state_mut().tab = crate::panels::Tab::Motion;
    h.state_mut().studio.time = 2.5;
    settle(&mut h);
    shoot(&mut h, "cinema.png");
    h.get_by_label("映画用").click();
    settle(&mut h);
    h.get_by_label("Cycles で撮影").scroll_to_me();
    settle(&mut h);
    assert!(h.query_by_label("合焦距離").is_some());
    shoot(&mut h, "cine-lens.png");
    h.get_by_label("構図とピントの試算").click();
    settle(&mut h);
    reach(&mut h, "このコマを試算");
    assert!(
        h.query_by_label("画枠のみで遮蔽は未検査。ぼけは円形開口、被写界深度は直径1 pxで試算。シャッターは計画値で描画には未反映。")
            .is_some()
    );
    h.get_by_label("画枠のみで遮蔽は未検査。ぼけは円形開口、被写界深度は直径1 pxで試算。シャッターは計画値で描画には未反映。")
        .scroll_to_me();
    settle(&mut h);
    shoot(&mut h, "shot-plan.png");
    h.get_by_label("プレビュー").scroll_to_me();
    settle(&mut h);
    h.get_by_label("プレビュー").click();
    settle(&mut h);
    assert!(h.query_by_label("静止画を撮る").is_some());
    // 出来た動画が、処理の欄に並ぶ
    h.state_mut().studio.movie.size = [1280, 720];
    h.state_mut().studio.range = Some([1.0, 1.5]);
    settle(&mut h);
    let before = store.jobs().unwrap().len();
    reach(&mut h, "動画を書き出す");
    assert_eq!(store.jobs().unwrap().len(), before + 1);
    wait_jobs(&mut h);
    assert!(h.query_by_label("動画を開く").is_some());
    shoot(&mut h, "movie.png");
}

// Integrity: INV-009, INV-022
#[test]
#[ignore = "e2e: 実物の Blender と GPU が要る"]
fn e2e_ui_moves_the_camera_and_makes_a_movie_of_the_chosen_range() {
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "mcp");
    let store = kai.create_project("画面").unwrap();
    let call = |name: &str, v: serde_json::Value| kai_core::tools::call(&kai, name, v).unwrap().value;
    let w = call("world_create", serde_json::json!({"project": "画面", "name": "w"}))["world_id"].as_str().unwrap().to_string();
    let ops = serde_json::json!([{"op": "set_camera", "name": "前", "location": [0, 2, 8], "look_at": [0, 0, 0]}]);
    call("world_edit", serde_json::json!({"project": "画面", "world_id": w, "base_generation": 1, "operations": ops}));
    let camera = || kai.world(&store, &w).unwrap().1.cameras[0].clone();
    let mut h = open_drawing(d.path());
    click(&mut h, "撮影");
    wait_world(&mut h);
    assert!(h.state().movie_blocked().is_some(), "動きが無ければ書き出せない");

    // ひな型を入れて、戻して、もう一度入れる
    click(&mut h, "0.00 秒から動きを付ける");
    wait_world(&mut h);
    let made = camera();
    assert_eq!((made.keyframes.len(), made.keyframes[1].time), (2, 5.0));
    click(&mut h, "元に戻す");
    wait_world(&mut h);
    assert!(camera().keyframes.is_empty());
    click(&mut h, "0.00 秒から動きを付ける");
    wait_world(&mut h);
    assert_eq!(camera(), made);

    // 下の「動き」: 再生・一時停止・キーへ移る・出入りの切り替え
    h.state_mut().bottom = true;
    h.state_mut().tab = crate::panels::Tab::Motion;
    settle(&mut h);
    h.get_by_role_and_label(Role::Button, "再生").click();
    h.run_steps(5);
    let t = h.state().studio.time;
    assert!(h.state().studio.playing && t > 0.0);
    h.get_by_role_and_label(Role::Button, "一時停止").click();
    settle(&mut h);
    let t = h.state().studio.time;
    settle(&mut h);
    assert!(!h.state().studio.playing && h.state().studio.time == t, "一時停止では、その時刻に留まる");
    click(&mut h, "次のキーへ");
    assert_eq!(h.state().studio.time, 5.0);
    h.get_by_role_and_label(Role::CheckBox, "滑らか").click();
    settle(&mut h);
    wait_world(&mut h);
    assert!(camera().keyframes.iter().all(|k| k.ease.is_linear()));

    // 範囲を決めて書き出す
    h.state_mut().studio.time = 0.5;
    settle(&mut h);
    click(&mut h, "ここまで");
    h.state_mut().studio.movie = crate::movie::MovieForm { fps: 24, size: [320, 180], quality: kai_core::world::Quality::Draft };
    settle(&mut h);
    reach(&mut h, "動画を書き出す");
    wait_jobs(&mut h);
    let j = store.jobs().unwrap().remove(0);
    let m: kai_core::movie::Movie = serde_json::from_value(j.result.unwrap()).unwrap();
    assert_eq!((m.format.as_str(), m.frames, m.fps, m.width), ("mp4", 12, 24, 320));
    assert!(store.root().join(&m.path).is_file() && h.query_by_label("動画を開く").is_some());
}

#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_selects_a_moving_object_where_it_is_shown() {
    use crate::world::{Pick, Stage};
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "mcp");
    kai.create_project("画面").unwrap();
    let call = |name: &str, v: serde_json::Value| kai_core::tools::call(&kai, name, v).unwrap().value;
    let a = call(
        "mesh_create_primitive",
        serde_json::json!({"project": "画面", "name": "箱", "primitive": {"shape": "box", "size": [2, 2, 2]}}),
    );
    let w = call("world_create", serde_json::json!({"project": "画面", "name": "w"}))["world_id"].clone();
    let node = call("world_edit", serde_json::json!({"project": "画面", "world_id": w, "base_generation": 1, "operations": [{"op": "place", "asset_id": a["asset_id"]}]}))["ids"][0].clone();
    call(
        "world_edit",
        serde_json::json!({"project": "画面", "world_id": w, "base_generation": 2, "operations": [{"op": "update", "node_id": node, "keyframes": [{"time": 0, "location": [0, 1, 0]}, {"time": 2, "location": [12, 1, 0]}]}]}),
    );
    let mut h = open(d.path());
    h.state_mut().stage = Stage::World;
    wait_world(&mut h);
    let look = |h: &mut Ui, x: f32, time: f32| {
        let s = h.state_mut();
        s.view.camera = kai_render::Camera { target: glam::Vec3::new(x, 1.0, 0.0), distance: 12.0, ..Default::default() };
        s.studio.time = time;
        s.studio.pick = Pick::Sky;
        settle(h);
        let c = h.state().view.rect.center();
        h.hover_at(c);
        h.drag_at(c);
        h.run_steps(1);
        h.drop_at(c);
        settle(h);
        matches!(&h.state().studio.pick, Pick::Node(n) if *n == node.as_str().unwrap())
    };
    assert!(look(&mut h, 0.0, 0.0), "止まっている所で選べる");
    assert!(look(&mut h, 12.0, 2.0), "動いた先で選べる");
    assert!(!look(&mut h, 0.0, 2.0), "もう居ない所では選べない");
}

#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_keeps_a_move_made_in_the_middle_of_a_motion() {
    use crate::world::Stage;
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "mcp");
    let store = kai.create_project("画面").unwrap();
    let call = |name: &str, v: serde_json::Value| kai_core::tools::call(&kai, name, v).unwrap().value;
    let a = call(
        "mesh_create_primitive",
        serde_json::json!({"project": "画面", "name": "箱", "primitive": {"shape": "box", "size": [2, 2, 2]}}),
    );
    let w = call("world_create", serde_json::json!({"project": "画面", "name": "w"}))["world_id"].as_str().unwrap().to_string();
    let node = call("world_edit", serde_json::json!({"project": "画面", "world_id": w, "base_generation": 1, "operations": [{"op": "place", "asset_id": a["asset_id"]}]}))["ids"][0].clone();
    call(
        "world_edit",
        serde_json::json!({"project": "画面", "world_id": w, "base_generation": 2, "operations": [{"op": "update", "node_id": node, "keyframes": [{"time": 0, "location": [0, 1, 0]}, {"time": 4, "location": [12, 1, 0]}]}]}),
    );
    let at = |t: f32| {
        let s = kai.world(&store, &w).unwrap().1;
        kai_core::service::world_matrix(&s.nodes, node.as_str().unwrap(), Some(t)).w_axis.truncate()
    };
    let mut h = open(d.path());
    h.state_mut().stage = Stage::World;
    wait_world(&mut h);
    h.state_mut().view.camera = kai_render::Camera { target: glam::Vec3::new(6.0, 1.0, 0.0), distance: 12.0, ..Default::default() };
    h.state_mut().studio.time = 2.0;
    settle(&mut h);
    click(&mut h, "移動");
    let c = h.state().view.rect.center();
    let camera = h.state().view.camera;
    drag(&mut h, c, vec2(120.0, 0.0));
    wait_world(&mut h);
    let moved = at(2.0);
    assert_eq!(h.state().view.camera, camera, "物を動かしている間、視点は回らない");
    let way = (moved - glam::Vec3::new(6.0, 1.0, 0.0)).normalize_or_zero();
    assert!(way.dot(camera.right()) > 0.99, "引いた向き (画面の右) へ動く: {moved}");
    assert!((moved - glam::Vec3::new(6.0, 1.0, 0.0)).length() > 0.5, "離すと元の位置に戻りました: {moved}");
    assert_eq!((at(0.0), at(4.0)), (glam::Vec3::new(0.0, 1.0, 0.0), glam::Vec3::new(12.0, 1.0, 0.0)), "ほかの時刻の姿勢は変わらない");
    // 右の数値欄は、いま見えている姿勢を出し、同じ時刻に書く
    type_value(&mut h, 0, "9");
    wait_world(&mut h);
    let typed = at(2.0);
    assert!((typed.x - 9.0).abs() < 1e-3 && (typed.z - moved.z).abs() < 1e-3, "{typed} {moved}");
    assert_eq!(kai.world(&store, &w).unwrap().1.nodes[0].keyframes.len(), 3);
}

// Integrity: INV-016
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_takes_works_over_and_copies_the_settings_for_ai() {
    use kai_core::relocate::{Outcome, previous_workspace, standard_workspace};
    let d = tempfile::tempdir().unwrap();
    let (old, new) = (d.path().join("KaiProjects"), d.path().join("Works"));
    let before = Kai::new(old.clone(), "cli");
    for name in ["紅凪", "雪山の道路"] {
        before.create_project(name).unwrap();
        let args = serde_json::json!({"project": name, "name": "箱", "primitive": {"shape": "box", "size": [1, 1, 1]}});
        kai_core::tools::call(&before, "mesh_create_primitive", args).unwrap();
    }
    Kai::new(new.clone(), "cli").create_project("画面").unwrap();
    let mut h = open(&new);
    h.state_mut().takeover.from = Some(old.clone());

    // 開いただけでは写さない
    click(&mut h, "ホーム");
    assert!(!new.join("紅凪").exists());
    let outcomes = |h: &mut Ui| {
        for _ in 0..40 {
            settle(h);
            if let Some(r) = &h.state().takeover.result {
                return r.as_ref().unwrap().iter().map(|c| c.outcome).collect::<Vec<_>>();
            }
        }
        panic!("引き継ぎが終わりません");
    };
    click(&mut h, "引き継ぐ");
    assert_eq!(outcomes(&mut h), [Outcome::Copied, Outcome::Copied]);
    h.state_mut().takeover.from = Some(previous_workspace());
    settle(&mut h);
    shoot(&mut h, "takeover.png");
    h.state_mut().takeover.from = Some(old.clone());
    // 場所の長さで窓の幅が変わるので、描き直してから押す
    settle(&mut h);

    // 引き継いだ後に元が変わったら、画面で分かる
    before.undo(&before.open_project("紅凪").unwrap(), None).unwrap();
    click(&mut h, "元と照合する");
    assert_eq!(outcomes(&mut h), [Outcome::Changed, Outcome::Unchanged]);
    click(&mut h, "紅凪");
    assert_eq!(h.state().open.as_ref().unwrap().snap.state.nodes.len(), 1, "引き継いだ側は変わらない");

    // AI の設定は、写すだけでファイルを書かない
    h.state_mut().takeover.cli = standard_workspace().ancestors().nth(2).map(|p| p.join("Programs").join("Kai").join("kai-cli.exe"));
    click(&mut h, "設定");
    click(&mut h, "AI 接続");
    // 写す文字の中身は kai-core の connect で確かめる。ここでは、押すと写したと知らせることを見る
    for (label, place) in [("Claude Code の設定をコピー", ".mcp.json"), ("Codex の設定をコピー", "config.toml")] {
        h.state_mut().notes.clear();
        click(&mut h, label);
        let notes = &h.state().notes;
        assert!(notes.iter().any(|n| n.text.starts_with("コピーしました") && n.text.contains(place)), "{label}");
    }
    // 文書用の絵には、この PC の一時フォルダではなく既定の場所を出す
    h.state_mut().kai.workspace = standard_workspace();
    settle(&mut h);
    shoot(&mut h, "ai-connect.png");
}

// Integrity: INV-017
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_first_time_from_the_sample_to_reopening() {
    use crate::commands::Cmd;
    let d = tempfile::tempdir().unwrap();
    let mut h = start(Kai::new(d.path().into(), "ui"), None);

    // 起動するとホーム。作品が無ければ、見本を勧める
    assert!(h.state().home && h.query_by_label("まだ作品がありません。").is_some());
    click(&mut h, "見本から始める");
    for _ in 0..40 {
        settle(&mut h);
        if h.state().open.as_ref().is_some_and(|o| o.models.len() == 11) {
            break;
        }
    }
    let store = h.state().open.as_ref().unwrap().store.clone();
    assert_eq!((h.state().home, h.state().open.as_ref().unwrap().snap.state.nodes.len()), (false, 11));

    // モデルを選び、決定版にする
    click(&mut h, "扉");
    shoot(&mut h, "main-sample.png");
    let asset = h.state().open.as_ref().unwrap().node().unwrap().asset.clone().unwrap();
    click(&mut h, "この版を決定版にする");
    assert!(store.last_final(&asset).unwrap().unwrap().revision_id.is_some());

    // 外して、設定を見て、パレットから元に戻す
    h.key_press(Key::Delete);
    settle(&mut h);
    assert_eq!(store.load().unwrap().state.nodes.len(), 10);
    click(&mut h, "設定");
    for page in ["描画と GPU", "エンジン", "AI 接続", "保存先", "スマホと端末", "ショートカット", "診断", "一般"]
    {
        click(&mut h, page);
    }
    h.key_press_modifiers(CTRL, Key::K);
    settle(&mut h);
    h.event(eframe::egui::Event::Text("もどす".into()));
    settle(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(store.load().unwrap().state.nodes.len(), 11);
    assert!(h.state().page.is_none() && h.state().palette.is_none(), "結果が見える所に戻る");
    // パレットを閉じた後も、キーが効く
    h.key_press_modifiers(CTRL, Key::Y);
    settle(&mut h);
    assert_eq!(store.load().unwrap().state.nodes.len(), 10);

    // 使えない操作は、理由を知らせるだけで何もしない
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, Cmd::Redo);
    assert!(h.state().notes.last().unwrap().text.contains("やり直すものはありません"));

    // ホームへ戻り、開き直す。眺めている間、作品は変わらない
    let state = store.load().unwrap();
    click(&mut h, "ホーム");
    assert!(h.state().home && matches!(&h.state().works, Some(Ok(l)) if l.len() == 1));
    let g = store.load().unwrap().project.generation;
    h.key_press_modifiers(CTRL, Key::Z);
    settle(&mut h);
    assert_eq!(store.load().unwrap().project.generation, g, "ホームでは、見えない作品を直さない");
    drop(h);
    let mut h = start(Kai::new(d.path().into(), "ui"), None);
    click(&mut h, "見本 雪の峠");
    assert_eq!(h.state().open.as_ref().unwrap().snap.state, state.state);
}

/// 一番小さい窓でも、どの画面のどのボタンも、横にはみ出さず、送れば見える。
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_reaches_every_button_in_the_smallest_window() {
    use crate::settings::Page;
    use crate::world::Stage;
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "ui");
    kai.create_sample("画面").unwrap();
    let mut h = open(d.path());
    let small = vec2(900.0, 600.0);
    h.set_size(small);
    settle(&mut h);
    let check = |h: &mut Ui, what: &str| {
        settle(h);
        let labels: Vec<_> =
            h.query_all_by_role(Role::Button).map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect())).collect();
        assert!(labels.len() > 8, "{what}");
        for (name, r) in labels {
            assert!(r.left() >= -1.0 && r.right() <= small.x + 1.0, "{what}: 「{name}」が横にはみ出しています {r:?}");
        }
        // 縦は、送った後に見える所へ来る
        let names: Vec<_> = h.query_all_by_role(Role::Button).filter_map(|n| n.accesskit_node().label()).collect();
        for name in names.iter().filter(|n| !n.is_empty()) {
            let Some(n) = h.query_all_by_role_and_label(Role::Button, name).last() else { continue };
            if n.rect().bottom() <= small.y && n.rect().top() >= 0.0 {
                continue;
            }
            n.scroll_to_me();
            h.run_steps(20);
            let r = h.query_all_by_role_and_label(Role::Button, name).last().unwrap().rect();
            assert!(r.top() >= 0.0 && r.bottom() <= small.y, "{what}: 「{name}」に届きません {r:?}");
        }
    };
    check(&mut h, "造形");
    click(&mut h, "壁");
    check(&mut h, "造形 (選択中)");
    shoot(&mut h, "small.png");
    h.state_mut().bottom = true;
    check(&mut h, "造形 (下の欄を広げた)");
    h.state_mut().bottom = false;
    for (s, name) in [(Stage::World, "世界"), (Stage::Cinema, "撮影")] {
        h.state_mut().stage = s;
        wait_world(&mut h);
        check(&mut h, name);
    }
    (h.state_mut().bottom, h.state_mut().tab) = (true, crate::panels::Tab::Motion);
    check(&mut h, "撮影 (下の「動き」を広げた)");
    h.state_mut().bottom = false;
    for p in [Page::General, Page::Gpu, Page::Engines, Page::Ai, Page::Place, Page::Phone, Page::Keys, Page::Diagnose] {
        h.state_mut().page = Some(p);
        check(&mut h, "設定");
    }
    click(&mut h, "ホーム");
    check(&mut h, "ホーム");
}

/// 文書用の画面。表紙も本物のレンダラーで描く。
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_home_shows_covers_and_failures_say_what_to_do() {
    use kai_core::service::{GenerateParams, JobOptions};
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "ui")
        .with_renderer(std::sync::Arc::new(kai_render::Headless::default()))
        .with_blender(Ok(kai_core::blender::Install { exe: d.path().join("消えた blender.exe"), version: "5.3.1".into() }));
    kai.create_sample("見本 雪の峠").unwrap();
    let store = kai.create_project("画面").unwrap();
    let add = |v: serde_json::Value| kai_core::tools::call(&kai, "mesh_create_primitive", v).unwrap();
    add(
        serde_json::json!({"project": "画面", "name": "球", "primitive": {"shape": "sphere", "radius": 0.5}, "location": [0, 0.5, 0], "material": {"base_color": [0.55, 0.05, 0.04, 1], "roughness": 0.25}}),
    );
    add(
        serde_json::json!({"project": "画面", "name": "台", "primitive": {"shape": "cylinder", "radius": 0.8, "height": 0.2}, "location": [0, -0.1, 0]}),
    );
    kai.create_project("空の作品").unwrap();
    let mut h = start(kai.clone(), None);
    for _ in 0..100 {
        settle(&mut h);
        if h.state().covers.len() == 3 {
            break;
        }
    }
    let shown = h.state().covers.values().filter(|c| c.is_some()).count();
    assert_eq!((h.state().covers.len(), shown), (3, 2), "空の作品には表紙が無い");
    // 壊れた作品の行は、kai-core が返すのと同じ形で渡す (返し方は kai-testkit の library.rs で確かめる)
    if let Some(Ok(l)) = &mut h.state_mut().works {
        l.push(serde_json::json!({"project": "壊れた作品", "error": {"code": "corrupt", "message": "project.json を読めません"}}));
    }
    settle(&mut h);
    shoot(&mut h, "home.png");
    // 開けない作品は、押しても何も起きない
    click(&mut h, "壊れた作品");
    assert!(h.state().home);

    click(&mut h, "画面");
    let part = serde_json::json!({"name": "部品", "parts": [{"name": "箱", "shape": "box", "size": [1, 1, 1]}]});
    let p: GenerateParams = serde_json::from_value(part).unwrap();
    // エンジンが無くて失敗した処理は、1 行の欄で分かり、広げると理由と次の行動が出る
    kai.generate(&store, p, JobOptions::default()).unwrap();
    wait_jobs(&mut h);
    let jobs = &h.state().open.as_ref().unwrap().jobs;
    assert!(h.query_by_label_contains("Blender 生成 が失敗しました").is_some(), "{jobs:?}");
    h.key_press_modifiers(CTRL, Key::J);
    settle(&mut h);
    assert!(h.state().bottom && h.query_by_label_contains("→ 設定の「エンジン」で").is_some());
    shoot(&mut h, "jobs.png");
    click(&mut h, "処理をやり直す");
    wait_jobs(&mut h);
    assert_eq!(h.state().open.as_ref().unwrap().jobs.len(), 2);
    click(&mut h, "エンジンの設定");
    assert!(h.state().page == Some(crate::settings::Page::Engines));
    shoot(&mut h, "settings-engines.png");
    click(&mut h, "設定を閉じる");
    click(&mut h, "縮める");
    assert!(!h.state().bottom);
    h.key_press_modifiers(CTRL, Key::K);
    settle(&mut h);
    shoot(&mut h, "palette.png");
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(h.state().palette.is_none());
    for (page, file) in [("描画と GPU", "settings-gpu.png"), ("ショートカット", "settings-keys.png")] {
        h.state_mut().page = Some(crate::settings::Page::General);
        settle(&mut h);
        click(&mut h, page);
        shoot(&mut h, file);
    }
}

/// 複製した作品は ID が同じ。選んだ方のフォルダを開き、開いていた方を直さない。
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_opens_the_chosen_one_of_two_copies() {
    let d = tempfile::tempdir().unwrap();
    let (old, new) = (d.path().join("元"), d.path().join("今"));
    let source = Kai::new(old.clone(), "cli").create_project("画面").unwrap();
    let kai = Kai::new(new.clone(), "ui");
    kai.take_over(&old, true, &|_, _| Ok(())).unwrap();
    let copy = kai.open_project("画面").unwrap();
    assert_eq!(source.load().unwrap().project.id, copy.load().unwrap().project.id);
    let mut s = kai.settings().0;
    kai.remember(&mut s, &source);
    kai.save_settings(&s).unwrap();

    let mut h = open(&new);
    click(&mut h, "ホーム");
    assert_eq!(h.get_all_by_role_and_label(Role::Button, "画面").count(), 2);
    // 置き場の外の方が後ろに並ぶ
    click(&mut h, "画面");
    click(&mut h, "箱");
    assert_eq!((source.load().unwrap().state.nodes.len(), copy.load().unwrap().state.nodes.len()), (1, 0));
}

fn secondary(h: &mut Ui, from: Pos2, to: Pos2) {
    use eframe::egui::{Event, PointerButton};
    h.hover_at(from);
    h.run_steps(2);
    // kittest の 1 コマは 0.25 秒。押して離すのは 1 コマで行う。
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    h.event(button(from, true));
    h.run_steps(1);
    if from != to {
        h.hover_at(to);
        h.run_steps(2);
    }
    h.event(button(to, false));
    settle(h);
}

// Integrity: INV-009, INV-013
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_context_menu_shows_the_pinned_model_and_each_edit_history() {
    use crate::world::Pick;
    use serde_json::json;
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "mcp");
    let store = kai.create_project("画面").unwrap();
    let call = |name: &str, args| kai_core::tools::call(&kai, name, args).unwrap().value;
    let made = call("mesh_create_primitive", json!({"project":"画面","name":"石の台座","primitive":{"shape":"box","size":[2,1,3]}}));
    let w = call("world_create", json!({"project":"画面","name":"城の中庭"}));
    call(
        "world_edit",
        json!({"project":"画面","world_id":w["world_id"],"base_generation":1,
        "operations":[{"op":"place","asset_id":made["asset_id"],"snap":"ground"}]}),
    );
    let mut h = open(d.path());
    let p = h.state().view.rect.center();
    secondary(&mut h, p, p);
    shoot(&mut h, "model-context.png");
    assert!(h.query_by_label("選んだ版を4方向から書き出す").is_some());
    assert!(h.state().open.as_ref().unwrap().node().is_some());
    assert!(h.query_by_label("選んだものを外す Delete").is_some());
    click(&mut h, "計測と検証を見る");
    assert!(h.query_by_label("石の台座　r1（造形）").is_some());
    assert_eq!(generation(&h), 2);
    // 造形を r2 にしても世界には以前の r1 を表示する。
    type_value(&mut h, 9, "3.5");
    click(&mut h, "この寸法で新しい版を作る");
    assert_eq!(h.state().measured().unwrap().1.measurement.size[0], 3.5);
    click(&mut h, "履歴");
    click(&mut h, "元に戻す");
    assert!(h.query_by_label("やり直し 1").is_some());
    assert!(h.query_by_label("AI の操作").is_some());
    shoot(&mut h, "edit-history.png");
    click(&mut h, "やり直す");
    assert!(h.query_by_label("やり直し 1").is_none());
    click(&mut h, "世界");
    wait_world(&mut h);
    settle(&mut h);
    assert!(h.query_by_label("世界　城の中庭 の操作履歴").is_some());
    let id = h.state().studio.state().unwrap().nodes[0].id.clone();
    h.state_mut().studio.pick = Pick::Node(id.clone());
    click(&mut h, "寄せる");
    h.state_mut().studio.pick = Pick::Sky;
    let p = h.state().view.rect.center();
    secondary(&mut h, p, p);
    assert!(matches!(&h.state().studio.pick, Pick::Node(v) if *v == id));
    shoot(&mut h, "world-context.png");
    click(&mut h, "計測と検証を見る");
    let r = h.state().measured().unwrap().1;
    assert_eq!((r.number, r.measurement.size[0]), (1, 2.0));
    assert!(h.query_by_label("石の台座　r1（世界に固定）").is_some());
    shoot(&mut h, "world-measure.png");
    let before = store.load().unwrap().project;
    let target = h.state().view.camera.target;
    secondary(&mut h, p, p + vec2(80.0, 40.0));
    assert_ne!(target, h.state().view.camera.target);
    assert!(h.query_by_label("計測と検証を見る").is_none());
    click(&mut h, "造形");
    let p = h.state().view.rect.left_bottom() + vec2(16.0, -65.0);
    secondary(&mut h, p, p);
    assert!(h.state().open.as_ref().unwrap().selected.is_none());
    assert!(h.query_by_label("選んだものを外す Delete").is_none());
    assert!(h.query_by_label("操作履歴を見る").is_some());
    assert_eq!(before, store.load().unwrap().project);

    // 比較を開いたまま、別のプロセスが現在版を r1 に戻しても、計測と書き出しは基準の r2。
    h.key_press(Key::Escape);
    settle(&mut h);
    click(&mut h, "石の台座");
    reach(&mut h, "比べる");
    let asset = made["asset_id"].as_str().unwrap();
    let base = h.state().measured().unwrap().1.id.clone();
    let first = made["revision_id"].as_str().unwrap();
    assert_ne!(base, first);
    kai.set_current(&store, &kai_core::Edit { base_generation: Some(generation(&h)), ..Default::default() }, asset, first).unwrap();
    settle(&mut h);
    let o = h.state().open.as_ref().unwrap();
    assert_eq!(o.current(o.node().unwrap()).unwrap().id, first);
    assert_eq!(h.state().measured().unwrap().1.id, base);
    h.state_mut().kai = h.state().kai.clone().with_renderer(std::sync::Arc::new(Blank));
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, crate::commands::Cmd::Views);
    settle(&mut h);
    assert!(h.state().notes.iter().any(|n| n.text == "四方向の描画を試験で中断　幅 3.5"));

    // 作成前まで戻して開き直す。造形の一覧に無い版も、世界の配置から計測できる。
    drop(h);
    for _ in 0..3 {
        kai.undo(&store, Some(store.generation().unwrap())).unwrap();
    }
    assert!(store.load().unwrap().state.assets.is_empty());
    let mut h = open(d.path());
    click(&mut h, "世界");
    wait_world(&mut h);
    click(&mut h, "石の台座");
    click(&mut h, "計測");
    assert!(h.state().open.as_ref().unwrap().revisions.is_empty());
    assert_eq!(h.state().measured().unwrap().1.id, first);
    assert!(h.query_by_label("石の台座　r1（世界に固定）").is_some());
}

// Integrity: INV-009
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_ui_generates_and_undoes_surface_detail() {
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "mcp");
    let _store = kai.create_project("画面").unwrap();
    kai_core::tools::call(
        &kai,
        "mesh_create_primitive",
        serde_json::json!({"project":"画面","name":"石の台座","primitive":{"shape":"box","size":[2,1,3]}}),
    )
    .unwrap();
    let mut h = open(d.path());
    let p = h.state().view.rect.center();
    secondary(&mut h, p, p);
    h.key_press(Key::Escape);
    settle(&mut h);
    h.get_by_label("表面のディテール").scroll_to_me();
    settle(&mut h);
    h.get_by_label("表面のディテール").click();
    settle(&mut h);
    h.get_by_label("表面を生成").scroll_to_me();
    settle(&mut h);
    h.get_by_label("石").click();
    settle(&mut h);
    shoot(&mut h, "surface.png");
    click(&mut h, "表面を生成");
    for _ in 0..40 {
        if !h.state().production_pending && generation(&h) == 3 {
            break;
        }
        settle(&mut h);
    }
    assert_eq!(generation(&h), 3);
    assert_eq!(h.state().open.as_ref().unwrap().snap.state.nodes.len(), 2);
    click(&mut h, "元に戻す");
    assert_eq!(h.state().open.as_ref().unwrap().snap.state.nodes.len(), 1);
}

#[test]
#[ignore = "e2e: GPU"]
fn e2e_ui_applies_a_clip_to_the_selected_part_and_undoes_it() {
    use serde_json::json;
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "mcp");
    let store = kai.create_project("画面").unwrap();
    let call = |name: &str, v| kai_core::tools::call(&kai, name, v).unwrap().value;
    let a = call("mesh_create_primitive", json!({"project":"画面","name":"翼の軸","primitive":{"shape":"box","size":[4,0.25,1]}}));
    let w = call("world_create", json!({"project":"画面","name":"翼の動き"}))["world_id"].as_str().unwrap().to_string();
    let node=call("world_edit",json!({"project":"画面","world_id":w,"base_generation":1,"operations":[{"op":"place","asset_id":a["asset_id"],"location":[0,1,0]}]}))["ids"][0].as_str().unwrap().to_string();
    let mut h = open(d.path());
    click(&mut h, "世界");
    wait_world(&mut h);
    h.state_mut().studio.pick = crate::world::Pick::Node(node);
    h.state_mut().bottom = true;
    h.state_mut().tab = crate::panels::Tab::Motion;
    settle(&mut h);
    h.get_by_label("動きのライブラリ").click();
    settle(&mut h);
    let read = || kai.world(&store, &w).unwrap().1.nodes[0].keyframes.clone();
    assert!(read().is_empty());
    shoot(&mut h, "motion-library.png");
    click(&mut h, "動きを追加");
    wait_world(&mut h);
    let keys = read();
    assert_eq!(keys.len(), 11);
    assert_eq!(keys[10].time, 2.);
    assert!((keys[1].transform.euler_deg()[2] - 32.).abs() < 0.001);
    click(&mut h, "次のキーへ");
    assert_eq!(h.state().studio.time, keys[1].time);
    shoot(&mut h, "motion-strip.png");
    click(&mut h, "接地を検査");
    for _ in 0..40 {
        if !h.state().production_pending {
            break;
        }
        settle(&mut h);
    }
    assert!(!h.state().production_pending);
    assert!(h.query_all_by_label_contains("最小のすき間").next().is_some());
    assert_eq!(read(), keys);
    shoot(&mut h, "contact.png");
    click(&mut h, "このキーを削除");
    wait_world(&mut h);
    assert_eq!(read().len(), 10);
    click(&mut h, "元に戻す");
    wait_world(&mut h);
    assert_eq!(read(), keys);
    click(&mut h, "元に戻す");
    wait_world(&mut h);
    assert!(read().is_empty());
}

// Integrity: INV-025
#[test]
#[ignore = "e2e: GPU"]
fn e2e_ui_bakes_a_contact_then_undoes_the_marks_and_keys() {
    use serde_json::json;
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "mcp");
    let store = kai.create_project("画面").unwrap();
    let call = |name: &str, v| kai_core::tools::call(&kai, name, v).unwrap().value;
    let a = call(
        "mesh_create_primitive",
        json!({"project":"画面","name":"支柱","primitive":{"shape":"cylinder","height":0.9,"radius":0.04},
        "material":{"name":"塗装","base_color":[0.65,0.11,0.04,1]}}),
    );
    let w = call("world_create", json!({"project":"画面","name":"斜面の接触"}))["world_id"].as_str().unwrap().to_string();
    let placed = call(
        "world_edit",
        json!({"project":"画面","world_id":w,"base_generation":1,"operations":[
            {"op":"place","asset_id":a["asset_id"],"location":[0,0.8,0]},
            {"op":"set_terrain","terrain":{"size_m":10,"cells":128,"focus":0.08,"relief":{"kind":"slope","grade_percent":25,"direction_deg":90},"surface":{"snow":1}}}
        ]}),
    );
    let id = placed["ids"][0].as_str().unwrap().to_string();
    call(
        "world_edit",
        json!({"project":"画面","world_id":w,"base_generation":2,"operations":[
            {"op":"update","node_id":id,"keyframes":[{"time":0,"location":[0,0.8,0]},{"time":0.5,"location":[0,0.46,0]},
            {"time":1,"location":[0.2,0.51,0]},{"time":1.5,"location":[0.2,0.8,0]}]}
        ]}),
    );
    let read = || kai.world(&store, &w).unwrap().1;
    let original = read();
    let mut h = open(d.path());
    click(&mut h, "世界");
    wait_world(&mut h);
    h.state_mut().studio.pick = crate::world::Pick::Node(id);
    h.state_mut().bottom = true;
    h.state_mut().tab = crate::panels::Tab::Motion;
    h.state_mut().studio.time = 0.55;
    settle(&mut h);
    reach(&mut h, "物理と VFX");
    click(&mut h, "地形に合わせる");
    click(&mut h, "この面で検査");
    for _ in 0..40 {
        if !h.state().production_pending {
            break;
        }
        settle(&mut h);
    }
    assert!(h.query_all_by_label_contains("最大の滑りへ").next().is_some());
    assert_eq!(read(), original);
    h.get_by_label("雪").click();
    settle(&mut h);
    shoot(&mut h, "contact-effects.png");
    click(&mut h, "接触をベイク");
    wait_world(&mut h);
    let baked = read();
    assert_eq!(baked.impacts.len(), 1);
    assert_eq!(baked.impacts[0].event.particles, 48);
    assert!((baked.impacts[0].event.time_s - 0.5).abs() < 0.0001);
    assert_eq!(baked.nodes[0].keyframes.len(), 46);
    click(&mut h, "跡と粒をすべて外す");
    wait_world(&mut h);
    assert!(read().impacts.is_empty());
    assert_eq!(read().nodes, baked.nodes);
    click(&mut h, "元に戻す");
    wait_world(&mut h);
    assert_eq!(read(), baked);
    click(&mut h, "元に戻す");
    wait_world(&mut h);
    assert_eq!(read(), original);
    h.get_by_label("世界条件").click();
    settle(&mut h);
    click(&mut h, "雪と横風");
    shoot(&mut h, "world-weather.png");
    click(&mut h, "世界条件を適用");
    wait_world(&mut h);
    assert_eq!(read().weather.snowfall, 128);
    click(&mut h, "元に戻す");
    wait_world(&mut h);
    assert_eq!(read(), original);
    // 短い検査区間で先頭標本を選ぶ。表示用の小数桁数に丸めず、0 秒と原形も区別する。
    h.get_by_label("接触と飛散").click();
    for start in [1. / 30., 0.] {
        h.state_mut().studio.range = Some([start, start + 1. / 30.]);
        settle(&mut h);
        click(&mut h, "この面で検査");
        for _ in 0..40 {
            if !h.state().production_pending {
                break;
            }
            settle(&mut h);
        }
        click(&mut h, &format!("最小のすき間へ　{start:.3} 秒"));
        settle(&mut h);
        assert_eq!(h.state().studio.sample_time(), Some(start));
        assert_eq!(h.state().studio.compared("w", "c").time, Some(start));
    }
    shoot(&mut h, "contact-zero.png");
    click(&mut h, "原形へ");
    assert_eq!(h.state().studio.sample_time(), None);
    assert_eq!(read(), original);
}

// Integrity: INV-025
#[test]
#[ignore = "e2e: GPU"]
fn e2e_ui_bakes_rigid_translation_then_undoes_it() {
    use serde_json::json;
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "mcp");
    let store = kai.create_project("画面").unwrap();
    let call = |name: &str, v| kai_core::tools::call(&kai, name, v).unwrap().value;
    let a = call("mesh_create_primitive", json!({"project":"画面","name":"荷箱","primitive":{"shape":"box","size":[0.5,0.5,0.5]}}));
    let w = call("world_create", json!({"project":"画面","name":"落下試験"}))["world_id"].as_str().unwrap().to_string();
    let placed = call(
        "world_edit",
        json!({"project":"画面","world_id":w,"base_generation":1,"operations":[
            {"op":"place","asset_id":a["asset_id"],"location":[0,1.25,0]},
            {"op":"set_terrain","terrain":{"size_m":10,"cells":64,"relief":{"kind":"flat"}}}
        ]}),
    );
    let id = placed["ids"][0].as_str().unwrap().to_string();
    let read = || kai.world(&store, &w).unwrap().1;
    let before = read();
    let mut h = open(d.path());
    click(&mut h, "世界");
    wait_world(&mut h);
    h.state_mut().studio.pick = crate::world::Pick::Node(id.clone());
    h.state_mut().bottom = true;
    h.state_mut().tab = crate::panels::Tab::Motion;
    settle(&mut h);
    reach(&mut h, "物理と VFX");
    h.get_by_label("落下と滑走").click();
    settle(&mut h);
    h.get_by_label("砂").click();
    settle(&mut h);
    shoot(&mut h, "rigid-translation.png");
    click(&mut h, "落下と滑走をベイク");
    wait_world(&mut h);
    let baked = read();
    let first = baked.bodies[&id].first_hit_s.unwrap();
    assert!((first - (2.0_f32 / 9.81).sqrt()).abs() < 1e-5);
    assert!(baked.nodes[0].keyframes.iter().any(|k| k.time == first && (k.transform.translation[1] - 0.25).abs() < 1e-6));
    assert_eq!(baked.impacts.len(), 1);
    assert_eq!(baked.impacts[0].event.time_s, first);
    assert_eq!(baked.impacts[0].event.preset, kai_core::geom::impact::Preset::Sand);
    assert!(h.query_all_by_label_contains("法線力積").next().is_some());
    click(&mut h, "元に戻す");
    wait_world(&mut h);
    assert_eq!(read(), before);
    click(&mut h, "やり直す");
    wait_world(&mut h);
    assert_eq!(read(), baked);
}

#[path = "../../../fixtures/screens/animated_plate.rs"]
mod clip_fixture;

#[test]
#[ignore = "e2e: GPU"]
fn e2e_ui_transfers_and_undoes_a_glb_rotation() {
    use serde_json::json;
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "mcp");
    let store = kai.create_project("画面").unwrap();
    let call = |name: &str, v| kai_core::tools::call(&kai, name, v).unwrap().value;
    let a = call("mesh_create_primitive", json!({"project":"画面","name":"翼腕","primitive":{"shape":"box","size":[4,0.25,1]}}));
    clip_fixture::prepare_import(store.root());
    call("asset_import", json!({"project":"画面","path":"imports/fold.glb","name":"往復の見本"}));
    let w = call("world_create", json!({"project":"画面","name":"翼"}))["world_id"].as_str().unwrap().to_string();
    let id=call("world_edit",json!({"project":"画面","world_id":w,"base_generation":1,"operations":[{"op":"place","asset_id":a["asset_id"],"location":[0,1,0]}]}))["ids"][0].as_str().unwrap().to_string();
    let mut h = open(d.path());
    click(&mut h, "世界");
    wait_world(&mut h);
    h.state_mut().studio.pick = crate::world::Pick::Node(id);
    h.state_mut().bottom = true;
    h.state_mut().tab = crate::panels::Tab::Motion;
    settle(&mut h);
    h.get_by_label("動きのライブラリ").click();
    settle(&mut h);
    click(&mut h, "GLB の動き");
    h.get_by_value("モデルを選択").click();
    settle(&mut h);
    shoot(&mut h, "clip-source.png");
    h.get_all_by_label("往復の見本").next().unwrap().click();
    settle(&mut h);
    reach(&mut h, "回転を読み込む");
    for _ in 0..40 {
        if !h.state().production_pending {
            break;
        }
        settle(&mut h);
    }
    let read = || kai.world(&store, &w).unwrap().1.nodes[0].keyframes.clone();
    assert!(read().is_empty());
    h.get_by_label("回転を移す").scroll_to_me();
    settle(&mut h);
    shoot(&mut h, "clip.png");
    click(&mut h, "回転を移す");
    wait_world(&mut h);
    assert_eq!(read().len(), 3);
    assert!((read()[1].transform.euler_deg()[2] - 60.).abs() < 0.001);
    click(&mut h, "元に戻す");
    wait_world(&mut h);
    assert!(read().is_empty());
}
