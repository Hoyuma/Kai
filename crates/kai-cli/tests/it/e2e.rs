//! 実物の Blender と GPU を使う確認。`cargo xtask e2e` で実行する。
use crate::Client;
use serde_json::{Value, json};
use std::path::Path;

fn cup() -> Value {
    json!({"project": "e2e", "name": "基準部品", "prompt": "穴のあいた赤い台と、寝かせた軸", "wait_seconds": 50, "parts": [
        {"name": "台", "shape": "box", "size": [2.0, 0.5, 1.0], "location": [0, 0.25, 0], "material": {"name": "赤", "base_color": [0.7, 0.05, 0.04, 1], "metallic": 0.25, "roughness": 0.4},
         "cuts": [{"shape": "box", "size": [0.5, 1.0, 0.5]}]},
        {"name": "軸", "shape": "cylinder", "size": [0.4, 1.6, 0.4], "location": [0, 1, 0], "rotation_deg": [0, 0, 90], "segments": 64, "material": {"name": "鋼", "base_color": [0.5, 0.5, 0.52, 1], "metallic": 1, "roughness": 0.3}}
    ]})
}

fn hash(root: &Path, rev: &str, f: &str) -> String {
    kai_core::store::sha256_file(&root.join("revisions").join(rev).join(f)).unwrap().0
}

fn near(v: &Value, want: [f64; 3]) -> bool {
    (0..3).all(|i| (v[i].as_f64().unwrap() - want[i]).abs() < 2e-4)
}

// Integrity: INV-001, INV-005, INV-008
#[test]
#[ignore = "e2e: 実物の Blender と GPU が要る"]
fn e2e_generate_revise_restart_render_export() {
    let d = tempfile::tempdir().unwrap();
    let mut c = Client::start(d.path());
    c.ok("project_create", json!({"project": "e2e"}));
    let j = c.ok("blender_generate", cup());
    assert_eq!(j["status"], "succeeded", "{j}");
    let r = &j["result"];
    assert_eq!(r["verification"], "pass", "{}", r["checks"]);
    let m = &r["measurement"];
    // 台は Y 0〜0.5、軸は Y 0.8〜1.2
    assert!(near(&m["size"], [2.0, 1.2, 1.0]), "{}", m["size"]);
    // 体積: 台 2×0.5×1 − 穴 0.5×0.5×0.5、軸は 64 角柱
    let axis = 64.0 / 2.0 * (std::f64::consts::TAU / 64.0).sin() * 0.04 * 1.6;
    assert!((m["volume"].as_f64().unwrap() - (0.875 + axis)).abs() < 1e-3, "{}", m["volume"]);
    let red = m["materials"].as_array().unwrap().iter().find(|m| m["name"] == "赤").unwrap();
    for (k, v) in [("metallic", 0.25), ("roughness", 0.4)] {
        assert!((red[k].as_f64().unwrap() - v).abs() < 1e-5, "{red}");
    }
    assert!((red["base_color"][0].as_f64().unwrap() - 0.7).abs() < 1e-5);

    let (asset, one) = (r["asset_id"].clone(), r["revision_id"].as_str().unwrap().to_string());
    let root = d.path().join("e2e");
    let before = (hash(&root, &one, "source.blend"), hash(&root, &one, "display.glb"));
    // 原本 (.blend) を元に、台だけを広げた修正版を作る
    let j2 = c.ok("blender_generate", json!({"project": "e2e", "asset_id": asset, "note": "幅を 3 m に", "wait_seconds": 50, "edits": [{"object": "台", "size": [3.0, 0.5, 1.0]}]}));
    assert_eq!(j2["status"], "succeeded", "{j2}");
    let two = j2["result"]["revision_id"].as_str().unwrap().to_string();
    assert!(near(&j2["result"]["measurement"]["size"], [3.0, 1.2, 1.0]));
    // 穴も一緒に伸びたことを黙っていない
    let stretched = |j: &Value| j["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("角の丸めや穴も"));
    assert!(stretched(&j2), "{}", j2["warnings"]);
    assert_eq!(j2["result"]["node_ids"], json!([r["node_id"]]));
    // 部品ごとの照合が無いので、合格とは報告しない
    assert_eq!(j2["result"]["verification"], "unverified");
    assert_eq!((hash(&root, &one, "source.blend"), hash(&root, &one, "display.glb")), before);
    let diff = c.ok("revision_compare", json!({"project": "e2e", "a": one, "b": two}));
    assert!(near(&diff["size_difference_m"], [1.0, 0.0, 0.0]));

    // 穴の無い単純な部品なら、警告しない
    let plain = c.ok("blender_generate", json!({"project": "e2e", "name": "箱", "wait_seconds": 50, "parts": [{"name": "箱", "shape": "box", "size": [1, 1, 1], "bevel": {"width": 0.1}}]}));
    let args = json!({"project": "e2e", "asset_id": plain["result"]["asset_id"], "wait_seconds": 50, "edits": [{"object": "箱", "size": [2, 1, 1]}]});
    assert!(!stretched(&c.ok("blender_generate", args)));

    // 終了して、別のプロセスで開き直す
    let scene = c.ok("scene_inspect", json!({"project": "e2e"}));
    c.close();
    let mut c = Client::start(d.path());
    assert_eq!(c.ok("scene_inspect", json!({"project": "e2e"})), scene);
    let list = c.ok("revision_list", json!({"project": "e2e", "asset_id": asset}));
    assert_eq!((list["revisions"].as_array().unwrap().len(), &list["current"]), (2, &json!(two)));
    c.ok("revision_activate", json!({"project": "e2e", "asset_id": asset, "revision_id": one, "base_generation": scene["generation"]}));

    let p = c.ok("preview_capture", json!({"project": "e2e"}));
    assert!(std::fs::metadata(root.join(p["path"].as_str().unwrap())).unwrap().len() > 5000);
    let j = c
        .ok("blender_render", json!({"project": "e2e", "revision_id": one, "width": 320, "height": 200, "samples": 8, "wait_seconds": 50}));
    assert_eq!(j["status"], "succeeded", "{j}");
    let x = c.ok("asset_export", json!({"project": "e2e", "file": "out.glb"}));
    assert_eq!(x["checks"][0]["status"], "pass");

    // 書き出した原本を、外で作った .blend として取り込む
    c.ok("asset_export", json!({"project": "e2e", "file": "outside.blend", "revision_id": two, "role": "source"}));
    let i = c.ok("asset_import", json!({"project": "e2e", "path": "exports/outside.blend", "name": "外部制作", "wait_seconds": 50}));
    assert_eq!(i["status"], "succeeded", "{i}");
    assert!(near(&i["result"]["measurement"]["size"], [3.0, 1.2, 1.0]));
    let rev = i["result"]["revision_id"].as_str().unwrap();
    assert_eq!(hash(&root, rev, "source.blend"), hash(&root, &two, "source.blend"));
}

// Integrity: INV-011
#[test]
#[ignore = "e2e: 実物の Blender が要る"]
fn e2e_embedded_scripts_do_not_run() {
    let d = tempfile::tempdir().unwrap();
    let mark = d.path().join("ran.txt");
    let blend = d.path().join("evil.blend");
    let py = d.path().join("make.py");
    // 開いただけで動くスクリプトを埋め込んだファイルを作る
    let code = format!(
        "import bpy\nt = bpy.data.texts.new('evil.py')\nt.write(\"open(r'{}', 'w').write('x')\")\nt.use_module = True\nbpy.ops.wm.save_as_mainfile(filepath=r'{}')\n",
        mark.display().to_string().replace('\\', "/"),
        blend.display().to_string().replace('\\', "/")
    );
    std::fs::write(&py, code).unwrap();
    let exe = kai_core::blender::detect().unwrap().exe;
    let run = |a: &[&std::ffi::OsStr]| {
        assert!(std::process::Command::new(&exe).args(["--background", "--factory-startup"]).args(a).output().unwrap().status.success())
    };
    run(&["--python".as_ref(), py.as_os_str()]);
    // 許可すれば動くことを先に確かめる。動かないファイルでは確認にならない
    let _ = std::fs::remove_file(&mark);
    run(&["--enable-autoexec".as_ref(), blend.as_os_str()]);
    assert!(mark.exists(), "確認用のスクリプトが動いていません");
    std::fs::remove_file(&mark).unwrap();

    let ws = d.path().join("ws");
    let mut c = Client::start(&ws);
    c.ok("project_create", json!({"project": "x"}));
    std::fs::copy(&blend, ws.join("x/imports/evil.blend")).unwrap();
    let j = c.ok("asset_import", json!({"project": "x", "path": "imports/evil.blend", "wait_seconds": 50}));
    assert_eq!(j["status"], "succeeded", "{j}");
    assert!(!mark.exists(), "埋め込みスクリプトが実行されました");
}

// Integrity: INV-005
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_gpu_draws_the_right_shape_and_colour() {
    use kai_core::geom::{Material, Model, Part, Primitive};
    use kai_core::service::{PreviewItem, PreviewRequest};
    let mesh = Primitive::Box { size: [2.0, 1.0, 1.0] }.build().unwrap();
    let material = Material { base_color: [0.8, 0.02, 0.02, 1.0], ..Default::default() };
    let model = std::sync::Arc::new(Model {
        parts: vec![Part { name: "b".into(), parent: None, object: None, mesh, material, textures: Default::default() }],
        warnings: vec![],
    });
    let draw = |wireframe| {
        let items = vec![PreviewItem { model: model.clone(), world: glam::Mat4::IDENTITY, material: None }];
        kai_render::Headless::default()
            .pixels(&PreviewRequest { items, width: 400, height: 400, yaw_deg: 0.0, pitch_deg: 0.0, wireframe })
            .unwrap()
    };
    let px = draw(false);
    let red = |x: usize, y: usize| px[(y * 400 + x) * 4] > 90 && px[(y * 400 + x) * 4 + 1] < 80;
    let (mut lo, mut hi, mut n) = ([400usize; 2], [0usize; 2], 0usize);
    for y in 0..400 {
        for x in 0..400 {
            if red(x, y) {
                (lo, hi, n) = ([lo[0].min(x), lo[1].min(y)], [hi[0].max(x), hi[1].max(y)], n + 1);
            }
        }
    }
    let (w, h) = ((hi[0] - lo[0] + 1) as f32, (hi[1] - lo[1] + 1) as f32);
    // 正面から見た箱は 2:1 で、画面の中央にある。画像のバイト一致は求めない
    assert!((w / h - 2.0).abs() < 0.03, "{w} x {h}");
    assert!((lo[0] + hi[0]).abs_diff(399) <= 2, "{lo:?} {hi:?}");
    assert!(n as f32 > w * h * 0.97, "塗りつぶしが欠けています");
    let wire = draw(true);
    let filled = wire.chunks(4).filter(|p| p[0] > 90 && p[1] < 80).count();
    assert!(filled < n / 20, "ワイヤー表示で面が描かれています");
}

// Integrity: INV-005, INV-008
#[test]
#[ignore = "e2e: 実物の Blender と SolidCraft が要る"]
fn e2e_the_same_parts_agree_in_both_engines() {
    let d = tempfile::tempdir().unwrap();
    let mut c = Client::start(d.path());
    c.ok("project_create", json!({"project": "e2e"}));
    // 軸や符号の取り違えが必ず寸法と位置に出る、左右非対称の組み合わせ
    let parts = json!([
        {"name": "台", "shape": "box", "size": [2.0, 0.5, 1.0], "location": [0.3, 0.25, 0.7], "rotation_deg": [0, 25, 0], "bevel": {"width": 0.05, "segments": 8},
         "material": {"name": "赤", "base_color": [0.7, 0.05, 0.04, 1], "metallic": 0.25, "roughness": 0.4},
         "cuts": [{"shape": "box", "size": [0.5, 1.0, 0.3], "location": [0.3, 0, -0.1], "rotation_deg": [0, 30, 0]},
                  {"shape": "cylinder", "size": [0.2, 1.0, 0.2], "location": [-0.6, 0, 0.2], "segments": 128}]},
        {"name": "軸", "shape": "cylinder", "size": [0.4, 1.6, 0.4], "location": [0, 1.2, -0.3], "rotation_deg": [20, 0, 90], "segments": 128},
        {"name": "先", "shape": "cone", "size": [0.4, 0.5, 0.4], "location": [1.5, 1.2, 0], "rotation_deg": [0, 0, -90], "segments": 128},
        {"name": "玉", "shape": "sphere", "size": [0.3, 0.3, 0.3], "location": [-1.5, 0.2, 0.4], "segments": 128},
        {"name": "輪", "shape": "torus", "size": [0.8, 0.1, 0.8], "location": [0, 2, 1], "rotation_deg": [70, 0, 0], "segments": 128}
    ]);
    let mut revs = Vec::new();
    for tool in ["blender_generate", "solidcraft_generate"] {
        let j = c.ok(tool, json!({"project": "e2e", "name": tool, "parts": parts, "wait_seconds": 50}));
        assert_eq!((&j["status"], &j["result"]["verification"]), (&json!("succeeded"), &json!("pass")), "{tool}: {j}");
        revs.push(j["result"].clone());
    }
    let (b, s) = (&revs[0], &revs[1]);
    for k in ["min", "max"] {
        for i in 0..3 {
            let (x, y) = (b["measurement"]["bounds"][k][i].as_f64().unwrap(), s["measurement"]["bounds"][k][i].as_f64().unwrap());
            assert!((x - y).abs() < 2e-3, "{k}[{i}]: Blender {x} / SolidCraft {y}");
        }
    }
    let (x, y) = (b["measurement"]["volume"].as_f64().unwrap(), s["solid"]["volume"].as_f64().unwrap());
    assert!((x / y - 1.0).abs() < 2e-3, "体積: Blender {x} / ソリッド {y}");
    let red = s["measurement"]["materials"].as_array().unwrap().iter().find(|m| m["name"] == "赤").expect("材質の名前");
    assert!(
        (red["base_color"][0].as_f64().unwrap() - 0.7).abs() < 0.01 && (red["metallic"].as_f64().unwrap() - 0.25).abs() < 1e-5,
        "{red}"
    );
    let files: Vec<&str> = s["files"].as_array().unwrap().iter().map(|f| f["role"].as_str().unwrap()).collect();
    assert_eq!(files, ["source", "solid", "display"]);
    c.ok("asset_export", json!({"project": "e2e", "file": "part.step", "revision_id": s["revision_id"], "role": "solid"}));
}

// Integrity: INV-005
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_gpu_mirrored_objects_show_their_outside() {
    use glam::{Mat4, Vec3};
    use kai_core::geom::{Material, Model, Part, Primitive};
    use kai_core::service::{PreviewItem, PreviewRequest};
    let gpu = kai_render::Headless::default();
    let draw = |p: Primitive, double_sided: bool, world: Mat4| {
        let material = Material { base_color: [0.8, 0.02, 0.02, 1.0], double_sided, ..Default::default() };
        let part = Part { name: "m".into(), parent: None, object: None, mesh: p.build().unwrap(), material, textures: Default::default() };
        let items = vec![PreviewItem { model: std::sync::Arc::new(Model { parts: vec![part], warnings: vec![] }), world, material: None }];
        gpu.pixels(&PreviewRequest { items, width: 300, height: 300, yaw_deg: 35.0, pitch_deg: 30.0, wireframe: false }).unwrap()
    };
    for p in [Primitive::Plane { size: [2.0, 1.0] }, Primitive::Box { size: [2.0, 1.0, 1.0] }] {
        for double in [false, true] {
            // 左右対称の形は、鏡像にしても同じに見えるはず
            let a = draw(p, double, Mat4::IDENTITY);
            let b = draw(p, double, Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)));
            let differ = a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| (0..3).any(|i| x[i].abs_diff(y[i]) > 12)).count();
            assert!(differ < 300 * 300 / 200, "{p:?} 両面 {double}: {differ} 画素が違う");
            assert!(a.chunks(4).filter(|x| x[0] > 90 && x[1] < 90).count() > 3000);
        }
    }
}

#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_gpu_wireframe_stays_within_the_memory_budget() {
    use kai_core::geom::{Material, Model, Part, Primitive, measure::model_bounds};
    use kai_render::{Camera, Item, Scene};
    let mesh = Primitive::Sphere { radius: 1.0, segments: 64 }.build().unwrap();
    let model = Model {
        parts: vec![Part {
            name: "s".into(),
            parent: None,
            object: None,
            mesh,
            material: Material::default(),
            textures: Default::default(),
        }],
        warnings: vec![],
    };
    let mut r = kai_render::Headless::default().renderer().unwrap();
    r.resize([64, 64]);
    let scene = |wireframe| Scene {
        items: vec![Item {
            key: "s",
            model: &model,
            world: glam::Mat4::IDENTITY,
            material: None,
            selected: false,
            ghost: false,
            bounds: model_bounds(&model, glam::Mat4::IDENTITY),
        }],
        camera: Camera::default(),
        wireframe,
        grid: false,
    };
    assert!(r.render(&scene(false)).is_empty());
    let solid = r.bytes();
    r.budget = solid + 100;
    let problems = r.render(&scene(true));
    assert!(problems.len() == 1 && problems[0].contains("上限"), "{problems:?}");
    assert_eq!(r.bytes(), solid, "予算を超えて確保しています");
    // 面の表示には戻れ、予算があれば線も描ける
    assert!(r.render(&scene(false)).is_empty());
    r.budget = u64::MAX;
    assert!(r.render(&scene(true)).is_empty() && r.bytes() > solid);
}

#[test]
#[ignore = "e2e: 実物の Blender と SolidCraft が要る"]
fn e2e_rounded_cone_is_not_reported_as_wrong() {
    let d = tempfile::tempdir().unwrap();
    let mut c = Client::start(d.path());
    c.ok("project_create", json!({"project": "e2e"}));
    let parts = json!([{"name": "円錐", "shape": "cone", "size": [0.4, 0.5, 0.4], "bevel": {"width": 0.05}}]);
    for tool in ["blender_generate", "solidcraft_generate"] {
        let j = c.ok(tool, json!({"project": "e2e", "name": "円錐", "wait_seconds": 50, "parts": parts}));
        assert_eq!(j["result"]["verification"], "pass", "{j}");
        // 縁を丸めた分、直径は小さくなっている
        assert!(j["result"]["measurement"]["size"][0].as_f64().unwrap() < 0.395, "{j}");
    }
}

// Integrity: INV-005, INV-008
#[test]
#[ignore = "e2e: 実物の Blender が要る"]
fn e2e_smooth_surfaces_are_cut_without_losing_their_shape() {
    use kai_core::geom::glb;
    let d = tempfile::tempdir().unwrap();
    let mut c = Client::start(d.path());
    c.ok("project_create", json!({"project": "e2e"}));
    // 半径 1・長さ 4 の円柱を、曲面で作る。法線の正解が分かる
    let ring = |x: f32, r: f32| -> Value {
        (0..16).map(|i| (i as f32 / 16.0 * std::f32::consts::TAU).sin_cos()).map(|(s, c)| json!([x, r * c, r * s])).collect()
    };
    let hole = json!({"sections": [[[-0.3, -2, -0.2], [0.3, -2, -0.2], [0.3, -2, 0.2], [-0.3, -2, 0.2]], [[-0.3, 2, -0.2], [0.3, 2, -0.2], [0.3, 2, 0.2], [-0.3, 2, 0.2]]]});
    let j = c.ok("blender_generate", json!({"project": "e2e", "name": "曲面", "wait_seconds": 50, "parts": [
        {"name": "胴", "shape": "loft", "location": [0, 1, 0], "loft": {"sections": [ring(-2.0, 1.0), ring(0.0, 1.0), ring(2.0, 1.0)], "steps": [8, 4]},
         "cuts": [{"shape": "loft", "loft": hole}, {"shape": "cylinder", "size": [0.5, 3, 0.5], "location": [1.2, 0, 0], "segments": 64}]},
        {"name": "羽根", "shape": "loft", "location": [0, 5, 0], "rotation_deg": [0, 30, 0],
         "loft": {"sections": [ring(1.0, 0.1), ring(2.0, 0.2)], "repeat": {"axis": "z", "count": 5}}}
    ]}));
    assert_eq!((&j["status"], &j["result"]["verification"]), (&json!("succeeded"), &json!("pass")), "{j}");
    assert!(j["result"]["measurement"]["volume"].is_number(), "閉じている");
    let file = d.path().join("e2e/revisions").join(j["result"]["revision_id"].as_str().unwrap()).join("display.glb");
    let model = glb::read(&std::fs::read(file).unwrap()).unwrap();
    let body = model.parts.iter().find(|p| p.object_name() == "胴").unwrap();
    // 側面に残った点の法線は、くり抜いた後も軸から外を向く
    let mut seen = 0;
    for (p, n) in body.mesh.positions.iter().zip(&body.mesh.normals) {
        let r = glam::Vec3::new(0.0, p[1] - 1.0, p[2]);
        let n = glam::Vec3::from(*n);
        if (r.length() - 1.0).abs() < 0.01 && p[0].abs() < 1.99 && n.dot(r) > 0.8 {
            seen += 1;
            assert!(n.dot(r.normalize()) > 0.998, "{p:?} {n:?}");
        }
    }
    assert!(seen > 500, "{seen}");
}

// Integrity: INV-001
#[test]
#[ignore = "e2e: 実物の Blender が要る"]
fn e2e_editing_one_object_leaves_objects_sharing_its_mesh_alone() {
    let d = tempfile::tempdir().unwrap();
    let ws = d.path().join("ws");
    let mut c = Client::start(&ws);
    c.ok("project_create", json!({"project": "x"}));
    // 同じメッシュを共有する 2 つの箱と、面ごとに材質が違う箱
    let py = d.path().join("make.py");
    let blend = ws.join("x/imports/shared.blend");
    let code = format!(
        "import bpy\nbpy.ops.wm.read_factory_settings(use_empty=True)\nm = [bpy.data.materials.new(n) for n in 'AB']\nbpy.ops.mesh.primitive_cube_add(size=1)\na = bpy.context.object\na.name = 'Left'\na.data.materials.append(m[0])\nb = a.copy()\nb.name = 'Right'\nb.location.x = 3\nbpy.context.collection.objects.link(b)\nbpy.ops.mesh.primitive_cube_add(size=1, location=(6, 0, 0))\nt = bpy.context.object\nt.name = 'Two'\nt.data.materials.append(m[0])\nt.data.materials.append(m[1])\nt.data.polygons[0].material_index = 1\nbpy.ops.mesh.primitive_cube_add(size=1, location=(9, 0, 0))\ns = bpy.context.object\ns.name = 'Scaled'\ns.scale = (2, -3, 4)\nbpy.ops.wm.save_as_mainfile(filepath='{}')\n",
        blend.display().to_string().replace('\\', "/")
    );
    std::fs::write(&py, code).unwrap();
    let exe = kai_core::blender::detect().unwrap().exe;
    let out = std::process::Command::new(exe).args(["--background", "--factory-startup", "--python"]).arg(&py).output().unwrap();
    assert!(blend.exists(), "{}", String::from_utf8_lossy(&out.stderr));
    let i = c.ok("asset_import", json!({"project": "x", "path": "imports/shared.blend", "wait_seconds": 50}));
    let parts = |c: &mut Client, r: &Value| {
        c.ok("revision_inspect", json!({"project": "x", "revision_id": r["result"]["revision_id"]}))["parts"].as_array().unwrap().clone()
    };
    // 材質で分かれた部品も、直すときに使う名前が分かる
    let two: Vec<Value> = parts(&mut c, &i).into_iter().filter(|p| p["object"] == "Two").collect();
    assert_eq!(two.len(), 2, "{two:?}");
    assert_ne!(two[0]["name"], two[0]["object"]);
    let new = json!({"name": "新", "base_color": [0, 0, 1, 1]});
    let edits = json!([{"object": "Left", "material": new}, {"object": two[0]["object"], "material": new}]);
    let e = c.ok("blender_generate", json!({"project": "x", "asset_id": i["result"]["asset_id"], "wait_seconds": 50, "edits": edits}));
    assert_eq!(e["status"], "succeeded", "{e}");
    c.ok("revision_activate", json!({"project": "x", "asset_id": i["result"]["asset_id"], "revision_id": i["result"]["revision_id"], "base_generation": e["result"]["generation"]}));
    let after = parts(&mut c, &e);
    let of = |n: &str| after.iter().find(|p| p["object"] == n).unwrap()["material"].as_str().unwrap().to_string();
    assert!(of("Left").starts_with("新") && of("Two").starts_with("新"));
    assert_eq!(of("Right"), "A", "頼んでいない物体の材質が変わりました");

    // 拡大率の残った物体を回しても、大きさは変わらない (Blender の 2×3×4 は、界では 2×4×3)
    let size = |c: &mut Client, edit: Value| {
        let r = c.ok(
            "blender_generate",
            json!({"project": "x", "asset_id": i["result"]["asset_id"], "wait_seconds": 50,
            "edits": [{"object": "Left", "delete": true}, {"object": "Right", "delete": true}, {"object": "Two", "delete": true}, edit]}),
        );
        assert_eq!(r["status"], "succeeded", "{r}");
        c.ok("revision_activate", json!({"project": "x", "asset_id": i["result"]["asset_id"], "revision_id": i["result"]["revision_id"], "base_generation": r["result"]["generation"]}));
        r["result"]["measurement"]["size"].clone()
    };
    let turned = size(&mut c, json!({"object": "Scaled", "rotation_deg": [0, 90, 0]}));
    assert!(near(&turned, [3.0, 4.0, 2.0]), "{turned}");
    let sized = size(&mut c, json!({"object": "Scaled", "size": [1, 1, 1]}));
    assert!(near(&sized, [1.0, 1.0, 1.0]), "{sized}");
}

// Integrity: INV-010
#[test]
#[ignore = "e2e: 実物の Blender が要る"]
fn e2e_review_page_has_a_turntable_and_accepts_the_reply() {
    let d = tempfile::tempdir().unwrap();
    let mut c = Client::start(d.path());
    c.ok("project_create", json!({"project": "e2e"}));
    let r = c.ok("blender_generate", cup())["result"].clone();
    let args = json!({"project": "e2e", "revision_ids": [r["revision_id"]], "frames": 3, "width": 320, "height": 400, "samples": 8, "wait_seconds": 50});
    let j = c.ok("review_export", args);
    assert_eq!(j["status"], "succeeded", "{j}");
    let html = std::fs::read_to_string(d.path().join("e2e").join(j["result"]["path"].as_str().unwrap())).unwrap();
    assert!(
        !html.contains("http://") && !html.contains("https://") && !html.contains("穴のあいた赤い台と"),
        "外部の参照か依頼文が入っています"
    );
    let data: Value = serde_json::from_str(html.split("id=\"data\">").nth(1).unwrap().split("</script>").next().unwrap()).unwrap();
    let rev = &data["revisions"][0];
    let frames: Vec<&str> = rev["frames"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
    assert!(frames.len() == 3 && frames.iter().all(|f| f.starts_with("data:image/webp;base64,UklGR")));
    assert!(frames[0] != frames[1] && frames[1] != frames[2], "向きが変わっていません");
    let reply = json!({"format": "kai.review", "version": 1, "revision_id": rev["id"], "fingerprint": rev["fingerprint"], "verdict": "accept", "comments": [], "created_at": "x"});
    c.ok("review_import", json!({"project": "e2e", "reply": reply.to_string()}));
    assert_eq!(c.ok("review_list", json!({"project": "e2e"}))["reviews"][0]["reply"]["verdict"], "accept");
}

// Integrity: INV-008
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_airflow_matches_known_shapes_and_feels_the_wheels_turn() {
    use kai_core::aero::{self, FlowSolver};
    use kai_core::geom::flow::{Front, Wheel, domain};
    use kai_core::geom::{Material, Model, Part, Primitive, Transform};
    let part = |name: &str, p: Primitive, at: [f32; 3], turn: [f32; 3]| {
        let mut t = Transform { translation: at, ..Default::default() };
        t.set_euler_deg(turn);
        let mesh = p.build().unwrap().transformed(t.matrix());
        Part { name: name.into(), parent: None, object: None, mesh, material: Material::default(), textures: Default::default() }
    };
    let solve = |parts: Vec<Part>, ground: bool, cells: u32, wheels: &[Wheel]| {
        let d = domain(&Model { parts, warnings: vec![] }, Front::PlusX, ground, cells, wheels).unwrap();
        let r = kai_flow::GpuFlow(kai_render::shared_gpu).solve(&d, 4.0, &mut |_| {}, &|| false).unwrap();
        let (v, _) = aero::report(&d, &r);
        // 2 つの測り方の一致と、空気の出入り。落ち着きと実測との一致は別に見る
        for c in v["checks"].as_array().unwrap().iter().filter(|c| c["id"] == "aero.two_ways" || c["id"] == "aero.mass") {
            assert_eq!(c["status"], "pass", "{v}");
        }
        v
    };
    let cd = |v: &Value| v["drag_coefficient"].as_f64().unwrap();
    let cube = solve(vec![part("箱", Primitive::Box { size: [1.0; 3] }, [0.0; 3], [0.0; 3])], false, 20, &[]);
    // 文献値は約 1.05
    assert!((0.95..1.2).contains(&cd(&cube)), "{cube}");
    let ball = solve(vec![part("球", Primitive::Sphere { radius: 0.5, segments: 128 }, [0.0; 3], [0.0; 3])], false, 24, &[]);
    assert!((0.08..0.25).contains(&cd(&ball)), "{ball}");
    // 上下対称の形に、上下の力は出ない
    assert!(cube["lift_area_m2"].as_f64().unwrap().abs() < 0.06, "{cube}");

    let car = || {
        let tyre = |n: &str, x: f32, z: f32| {
            part(n, Primitive::Cylinder { radius: 0.4, height: 0.3, segments: 64 }, [x, 0.4, z], [90.0, 0.0, 0.0])
        };
        let mut p = vec![part("車体", Primitive::Box { size: [4.0, 0.7, 1.2] }, [0.0, 0.85, 0.0], [0.0; 3])];
        for (n, x) in [("前輪", 1.2), ("後輪", -1.2)] {
            p.extend([tyre(n, x, 0.85), tyre(n, x, -0.85)]);
        }
        p
    };
    let wheels = ["前輪", "後輪"].map(|n| Wheel { parts: vec![n.into()] });
    let (turning, still) = (solve(car(), true, 80, &wheels), solve(car(), true, 80, &[]));
    assert_eq!((&turning["rolling_wheels"], &still["rolling_wheels"]), (&json!(2), &json!(0)));
    assert!(turning["front_lift_area_m2"].is_number() && still.get("front_lift_area_m2").is_none());
    println!("立方体 {:.3} / 球 {:.3} / 車輪 回る {:.3} 止まる {:.3}", cd(&cube), cd(&ball), cd(&turning), cd(&still));
    assert!((cd(&turning) - cd(&still)).abs() > 0.01, "回しても変わらない: {turning} {still}");
}

#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_airflow_and_previews_share_one_gpu_without_stalling() {
    use kai_core::aero::FlowSolver;
    use kai_core::geom::flow::{Front, domain};
    use kai_core::geom::{Material, Model, Part, Primitive};
    use kai_core::service::{PreviewItem, PreviewRequest};
    let mesh = Primitive::Box { size: [1.0; 3] }.build().unwrap();
    let part = Part { name: "箱".into(), parent: None, object: None, mesh, material: Material::default(), textures: Default::default() };
    let model = std::sync::Arc::new(Model { parts: vec![part], warnings: vec![] });
    let (tx, rx) = std::sync::mpsc::channel();
    // 計算と描画を 6 本ずつ、同時に始めては終える
    for i in 0..12 {
        let (tx, model) = (tx.clone(), model.clone());
        std::thread::spawn(move || {
            for _ in 0..3 {
                if i % 2 == 0 {
                    let d = domain(&model, Front::PlusX, false, 16, &[]).unwrap();
                    kai_flow::GpuFlow(kai_render::shared_gpu).solve(&d, 0.3, &mut |_| {}, &|| false).unwrap();
                } else {
                    let items = vec![PreviewItem { model: model.clone(), world: glam::Mat4::IDENTITY, material: None }];
                    let shot = PreviewRequest { items, width: 256, height: 256, yaw_deg: 30.0, pitch_deg: 20.0, wireframe: false };
                    kai_render::Headless::default().pixels(&shot).unwrap();
                }
            }
            tx.send(i).unwrap();
        });
    }
    drop(tx);
    for _ in 0..12 {
        rx.recv_timeout(std::time::Duration::from_secs(90)).expect("止まったか、途中で失敗した");
    }
}

// Integrity: INV-001, INV-005
#[test]
#[ignore = "e2e: GPU と MCP"]
fn e2e_four_views_use_one_revision_and_one_scale() {
    let d = tempfile::tempdir().unwrap();
    let mut c = Client::start(d.path());
    c.ok("project_create", json!({"project":"p"}));
    let created = c.ok("mesh_create_primitive", json!({"project":"p","name":"板","primitive":{"shape":"box","size":[3,2,1]}}));
    let id = &created["revision_id"];
    let args = json!({"project":"p","revision_id":id,"side":256});
    let before = c.ok("scene_inspect", json!({"project":"p"}));
    for side in [127, 1025] {
        assert!(c.tool("preview_views", json!({"project":"p","revision_id":id,"side":side})).0);
    }
    let response = c.ask("tools/call", json!({"name":"preview_views","arguments":args}));
    let result = &response["result"];
    assert_eq!(result["content"][1]["mimeType"], "image/png", "{}", result["content"][0]);
    let sheet = &result["structuredContent"];
    assert_eq!(&sheet["revision_id"], id);
    assert!(near(&sheet["size_m"], [3.0, 2.0, 1.0]));
    let file = d.path().join("p").join(sheet["path"].as_str().unwrap());
    let bytes = std::fs::read(&file).unwrap();
    let img = kai_core::geom::Image::decode(&bytes, 512 * 512 * 4).unwrap();
    assert_eq!((img.width, img.height), (512, 512));
    // 同じ辺の画素数を正面・右・上で比べる。背景と異なる画素の外接矩形。
    let extent = |col: usize, row: usize| {
        let mut lo = [256i32; 2];
        let mut hi = [-1i32; 2];
        for y in 0..256 {
            for x in 0..256 {
                let start = ((y + row * 256) * 512 + x + col * 256) * 4;
                if img.rgba[start..start + 3] != img.rgba[0..3] {
                    for (k, v) in [x as i32, y as i32].into_iter().enumerate() {
                        lo[k] = lo[k].min(v);
                        hi[k] = hi[k].max(v);
                    }
                }
            }
        }
        [hi[0] - lo[0] + 1, hi[1] - lo[1] + 1]
    };
    let [x, y] = extent(0, 0);
    let [z, y2] = extent(1, 0);
    let [x2, z2] = extent(0, 1);
    assert!(z > 20 && (x - 3 * z).abs() <= 4 && (y - 2 * z).abs() <= 3, "{x} {y} {z}");
    assert!((x - x2).abs() <= 1 && (y - y2).abs() <= 1 && (z - z2).abs() <= 1, "正面 {x}×{y} 右 {z}×{y2} 上 {x2}×{z2}");
    assert!(extent(1, 1)[0] > z);
    let next = c.ok("preview_views", args);
    assert_ne!(next["path"], sheet["path"]);
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(c.ok("scene_inspect", json!({"project":"p"})), before);
    let manifest = d.path().join("p/revisions").join(id.as_str().unwrap()).join("revision.json");
    let mut rev: Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    rev["id"] = json!("rev_00000000000000000000000000000000");
    std::fs::write(manifest, serde_json::to_vec(&rev).unwrap()).unwrap();
    assert!(c.tool("preview_views", json!({"project":"p","revision_id":id})).0);
    assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 2);
}
