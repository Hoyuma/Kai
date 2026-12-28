//! 本物の画面のコードに、キーとマウスのイベントを流して確かめる。描画に GPU を使う。
use crate::app::App;
use eframe::egui::{Key, Modifiers, Pos2, accesskit::Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use kai_core::Kai;
use std::path::Path;
use std::time::Duration;

type Ui = Harness<'static, App>;

fn open(ws: &Path) -> Ui {
    open_with(Kai::new(ws.into(), "ui"), ws)
}

fn open_with(kai: Kai, ws: &Path) -> Ui {
    let path = ws.join("画面");
    let mut setup = eframe::egui_wgpu::WgpuSetup::CreateNew(eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle());
    crate::use_gpu(&mut setup);
    let mut h =
        Harness::builder().with_size([1400.0, 1000.0]).wgpu_setup(setup).build_eframe(move |cc| App::new(cc, kai, Some(path)).unwrap());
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
    panic!("ジョブが終わりません");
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
}
impl kai_core::relay::Link for Canned {
    fn send(&self, _: &str, r: &kai_core::relay::Request) -> kai_core::Result<(u16, Vec<u8>)> {
        self.sent.lock().unwrap().push(format!("{} {}", r.method, r.path));
        let id = "0".repeat(32);
        let v = match (r.method, r.path) {
            ("GET", "/api/pc/state") => serde_json::json!({"replies": 0,
                "reviews": [{"id": format!("shr_{id}"), "title": "試作車 r1・r3", "size": 1, "expires": 1_799_000_000_000u64, "state": "ready"}],
                "devices": [{"id": format!("dev_{id}"), "name": "iPhone", "created": 1_798_400_000_000u64, "seen": 1_798_400_000_000u64}]}),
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
    click(&mut h, "スマホ");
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

/// UI テストは本物の窓を使わないので、コピーと貼り付けが Windows につながっているかを見られない。
/// 機能が外れると、ボタンは押せるのに何も起きなくなる。
#[test]
fn the_window_is_built_with_the_system_clipboard() {
    let line = include_str!("../../../Cargo.toml").lines().find(|l| l.starts_with("eframe = ")).unwrap();
    assert!(line.contains("\"clipboard\""), "{line}");
}
