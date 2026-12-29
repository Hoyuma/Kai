//! 世界の描画を、実物の GPU と Blender で確かめる。
use kai_core::service::JobOptions;
use kai_core::world::{Quality, WorldRenderParams, WorldRequest};
use kai_core::{Kai, PreviewRenderer, tools};
use kai_render::Headless;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

pub struct Set {
    pub _dir: tempfile::TempDir,
    pub kai: Kai,
    pub gpu: Arc<Headless>,
    pub world: String,
}

pub fn call(k: &Kai, name: &str, v: Value) -> Value {
    tools::call(k, name, v).map(|o| o.value).unwrap_or_else(|e| panic!("{name}: {e}"))
}

impl Set {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let gpu = Arc::new(Headless::default());
        let kai = Kai::new(dir.path().into(), "cli").with_renderer(gpu.clone());
        kai.create_project("p").unwrap();
        let world = call(&kai, "world_create", json!({"project": "p", "name": "w"}))["world_id"].as_str().unwrap().to_string();
        Self { _dir: dir, kai, gpu, world }
    }
    fn make(&self, name: &str, primitive: Value, material: Value) -> String {
        let v =
            call(&self.kai, "mesh_create_primitive", json!({"project": "p", "name": name, "primitive": primitive, "material": material}));
        v["asset_id"].as_str().unwrap().into()
    }
    pub fn edit(&self, ops: Value) -> Value {
        let g = call(&self.kai, "world_inspect", json!({"project": "p", "world_id": self.world}))["generation"].clone();
        call(&self.kai, "world_edit", json!({"project": "p", "world_id": self.world, "base_generation": g, "operations": ops}))
    }
    /// 露出前の線形の値と、画面の色。
    fn draw(&self, size: u32, quality: Quality) -> (Vec<[f32; 3]>, Vec<u8>) {
        let store = self.kai.open_project("p").unwrap();
        let (_, s, _) = self.kai.world(&store, &self.world).unwrap();
        let frame = self.kai.frame(&store, &s, None).unwrap();
        let view = s.camera(None).unwrap().view(None, s.environment.exposure_ev);
        let (px, linear, _, problems) =
            self.gpu.world(&WorldRequest { frame: &frame, view, width: size, height: size, quality, linear: true }).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        (linear.unwrap(), px)
    }
}

fn mean(px: &[[f32; 3]], size: u32, x: std::ops::Range<u32>, y: std::ops::Range<u32>) -> [f32; 3] {
    let n = (x.len() * y.len()) as f32;
    let s =
        y.flat_map(|j| x.clone().map(move |i| (j * size + i) as usize)).fold([0.0f32; 3], |s, k| std::array::from_fn(|c| s[c] + px[k][c]));
    s.map(|v| v / n)
}
/// 真上から原点を見るカメラ
fn above(height: f32) -> Value {
    json!({"op": "set_camera", "name": "上", "location": [0, height, 0.001], "look_at": [0, 0, 0], "focal_length_mm": 35})
}
fn flat_gray(s: &Set) -> String {
    s.make("板", json!({"shape": "plane", "size": [40, 40]}), json!({"name": "灰", "base_color": [0.5, 0.5, 0.5, 1], "roughness": 1}))
}

/// 雪山の道路 (`fixtures/worlds/snow-road.json`) を、ツールだけで組む。
pub fn golden(s: &Set) {
    let f: Value = serde_json::from_str(include_str!("../../../../fixtures/worlds/snow-road.json")).unwrap();
    let mut ids = std::collections::HashMap::new();
    for a in f["assets"].as_array().unwrap() {
        ids.insert(
            format!("${}", a["key"].as_str().unwrap()),
            s.make(a["name"].as_str().unwrap(), a["primitive"].clone(), a.get("material").cloned().unwrap_or(json!({}))),
        );
    }
    // 車は Blender が無くても試せるよう、同じ大きさの箱で代える
    ids.insert(
        "$car".into(),
        s.make(
            "車の代わり",
            json!({"shape": "box", "size": [4.4, 1.2, 1.9]}),
            json!({"base_color": [0.42, 0.012, 0.01, 1], "clearcoat": 1}),
        ),
    );
    let mut ops = f["operations"].clone();
    for o in ops.as_array_mut().unwrap() {
        if let Some(k) = o["asset_id"].as_str().map(String::from) {
            o["asset_id"] = json!(ids[&k]);
        }
    }
    s.edit(ops);
}

// Integrity: INV-005
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_light_has_the_stated_strength() {
    let s = Set::new();
    let plate = flat_gray(&s);
    s.edit(json!([{"op": "place", "asset_id": plate}, above(10.0), {"op": "set_environment", "environment": {"sun_elevation_deg": 50, "sky_intensity": 0}}]));
    let sun = call(&s.kai, "world_inspect", json!({"project": "p", "world_id": s.world}))["light"]["sun_irradiance_kw_m2"].clone();
    // 完全な拡散面: 放射輝度 = 反射率 / π × 放射照度 × sin(高度)。残りは表面の反射なので、暗い側へは外れない
    let (px, _) = s.draw(128, Quality::Draft);
    let got = mean(&px, 128, 54..74, 54..74);
    for k in 0..3 {
        let want = 0.5 / std::f32::consts::PI * sun[k].as_f64().unwrap() as f32 * 50f32.to_radians().sin();
        assert!((0.93..1.10).contains(&(got[k] / want)), "{k}: {} / {want}", got[k]);
    }
    // 点光源: 真下の放射照度 = P / (4π d²)
    s.edit(json!([{"op": "set_environment", "environment": {"sun_intensity": 0}}, {"op": "set_light", "light": {"name": "灯", "kind": "point", "location": [0, 2, 0], "power_w": 1000}}]));
    let (px, _) = s.draw(128, Quality::Draft);
    let want = 0.5 / std::f32::consts::PI / (4.0 * std::f32::consts::PI * 4.0);
    let got = mean(&px, 128, 63..65, 63..65)[1];
    assert!((0.93..1.10).contains(&(got / want)), "{got} / {want}");
}

// Integrity: INV-018
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_the_window_shows_each_side_where_it_is() {
    use kai_core::window::{Panorama, PanoramaRequest};
    let s = Set::new();
    // カメラは斜めを向く。正面・右・後ろ・左・上・下に、違う色の球を置く
    let eye = glam::Vec3::new(3.0, 20.0, -2.0);
    let front = glam::Vec3::new(1.0, 0.0, 2.0).normalize();
    let right = front.cross(glam::Vec3::Y);
    let up = glam::Vec3::Y;
    // 面の並びは +X, -X, +Y, -Y, +Z, -Z = 右・左・上・下・正面・後ろ
    let sides = [
        (right, [1., 0., 0.]),
        (-right, [0., 1., 0.]),
        (up, [0., 0., 1.]),
        (-up, [1., 1., 0.]),
        (front, [0., 1., 1.]),
        (-front, [1., 0., 1.]),
    ];
    let mut ops =
        vec![json!({"op": "set_camera", "name": "c", "location": eye.to_array(), "look_at": (eye + front * 5.0 - up).to_array()})];
    for (i, (d, c)) in sides.iter().enumerate() {
        let ball = s.make(
            &format!("球 {i}"),
            json!({"shape": "sphere", "radius": 1}),
            json!({"name": format!("色 {i}"), "base_color": [0, 0, 0, 1], "emissive": c, "roughness": 1}),
        );
        ops.push(json!({"op": "place", "asset_id": ball, "location": (eye + *d * 5.0).to_array()}));
    }
    s.edit(json!(ops));
    let store = s.kai.open_project("p").unwrap();
    let (_, w, _) = s.kai.world(&store, &s.world).unwrap();
    let frame = s.kai.frame(&store, &w, None).unwrap();
    let view = w.camera(None).unwrap().view(None, w.environment.exposure_ev);
    let made: Vec<Panorama> = s.gpu.panorama(&PanoramaRequest { frame: &frame, views: &[view], size: 256 }).unwrap();
    let open = |b: &[u8]| image::load_from_memory(b).unwrap().to_rgb8();
    assert_eq!(open(&made[0].flat).dimensions(), (1280, 960));
    let faces: Vec<_> = made[0].faces.iter().map(|f| open(f)).collect();
    for (f, (_, c)) in faces.iter().zip(sides) {
        assert_eq!(f.dimensions(), (256, 256));
        let p = f.get_pixel(128, 128).0.map(f32::from);
        for k in 0..3 {
            assert!(if c[k] > 0.5 { p[k] > 120.0 } else { p[k] < 110.0 }, "{p:?} は {c:?} のはず");
        }
    }
    // 正面の右の縁と、右の面の左の縁は、同じ景色につながる
    let gap: f32 = (0..256)
        .map(|y| {
            let (a, b) = (faces[4].get_pixel(255, y).0, faces[0].get_pixel(0, y).0);
            (0..3).map(|k| (f32::from(a[k]) - f32::from(b[k])).abs()).sum::<f32>() / 3.0
        })
        .sum::<f32>()
        / 256.0;
    assert!(gap < 6.0, "境目の差 {gap}");
}

// Integrity: INV-019
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_the_window_shows_the_same_reflection_on_both_sides_of_an_edge() {
    use kai_core::window::PanoramaRequest;
    let s = Set::new();
    let ball = s.make("鏡", json!({"shape": "sphere", "radius": 1, "segments": 96}), json!({"metallic": 1, "roughness": 0.1}));
    let lamp =
        s.make("灯", json!({"shape": "sphere", "radius": 4}), json!({"base_color": [0, 0, 0, 1], "emissive": [0, 2, 0], "roughness": 1}));
    // 正面と右の境目の球は、大きさの順で 8 番目。右だけに、もっと近い球が 7 つと、少し遠い球が 1 つある。
    // 面ごとに数えると、正面では 1 番目になって、映り方が変わる
    let at = |deg: f32, d: f32| [d * deg.to_radians().sin(), 0.0, -d * deg.to_radians().cos()];
    let mut ops = vec![
        json!({"op": "place", "asset_id": ball, "location": at(45.0, 6.0)}),
        json!({"op": "place", "asset_id": ball, "location": at(128.0, 6.6)}),
        json!({"op": "place", "asset_id": lamp, "location": at(225.0, 16.0)}),
        json!({"op": "set_camera", "name": "c", "location": [0, 0, 0], "look_at": [0, 0, -1]}),
        json!({"op": "set_environment", "environment": {"sun_intensity": 0, "sky_intensity": 0.02}}),
    ];
    ops.extend([(75.0, 2.2), (100.0, 2.2), (125.0, 2.2), (75.0, -2.2), (100.0, -2.2), (125.0, -2.2), (100.0, 0.0)].map(|(deg, y)| {
        let [x, _, z] = at(deg, 4.5);
        json!({"op": "place", "asset_id": ball, "location": [x, y, z]})
    }));
    s.edit(json!(ops));
    let store = s.kai.open_project("p").unwrap();
    let (_, w, _) = s.kai.world(&store, &s.world).unwrap();
    let frame = s.kai.frame(&store, &w, None).unwrap();
    let view = w.camera(None).unwrap().view(None, 0.0);
    let made = s.gpu.panorama(&PanoramaRequest { frame: &frame, views: &[view], size: 256 }).unwrap();
    let open = |b: &[u8]| image::load_from_memory(b).unwrap().to_rgb8();
    let (right, front) = (open(&made[0].faces[0]), open(&made[0].faces[4]));
    let (mut lit, mut worst) = (0, 0.0f32);
    // 1 行の雑音で決まらないよう、2 行ずつならす
    for y in (112..144).step_by(2) {
        let mean = |f: &image::RgbImage, x: u32| (y..y + 2).map(|y| f32::from(f.get_pixel(x, y).0[1])).sum::<f32>() / 2.0;
        let (a, b) = (mean(&front, 255), mean(&right, 0));
        lit += u32::from(a > 60.0);
        worst = worst.max((a - b).abs());
    }
    assert!(lit > 2, "境目の球に灯が映っている: {lit}");
    assert!(worst < 14.0, "境目の差 {worst}");
}

// Integrity: INV-005
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_shadows_fall_away_from_the_sun() {
    let s = Set::new();
    let plate = flat_gray(&s);
    let post = s.make("柱", json!({"shape": "box", "size": [0.5, 2, 0.5]}), json!({"base_color": [0.5, 0.5, 0.5, 1]}));
    // 太陽は +X の側、45 度。影は -X へ 2 m 伸びる
    s.edit(json!([{"op": "place", "asset_id": plate}, {"op": "place", "asset_id": post, "location": [0, 1, 0]}, above(12.0),
        {"op": "set_environment", "environment": {"sun_elevation_deg": 45, "sun_azimuth_deg": 90}}]));
    for q in [Quality::Draft, Quality::Standard, Quality::High] {
        let (px, _) = s.draw(256, q);
        // 画面の幅は 12 × 24 / 35 = 8.23 m。右が +X
        let at = |x: f32| {
            let c = (128.0 + x / 8.23 * 256.0) as u32;
            mean(&px, 256, c - 2..c + 2, 126..130)[1]
        };
        assert!(at(-1.2) < at(1.2) * 0.45, "{q:?}: 影 {} 日なた {}", at(-1.2), at(1.2));
        assert!(at(-2.8) > at(1.2) * 0.9, "{q:?}: 影は 2 m で終わる");
    }
}

// Integrity: INV-023
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_lamp_shadows_cache_only_the_first_eight_active_lights() {
    let s = Set::new();
    let floor = flat_gray(&s);
    let mut ops = vec![json!({"op":"place","asset_id":floor}), above(12.0)];
    for i in 0..10 {
        ops.push(json!({"op":"set_light","light":{"name":format!("灯{i}"),"kind":"point","location":[i,3,0],"power_w":i*100}}));
    }
    s.edit(json!(ops));
    let store = s.kai.open_project("p").unwrap();
    let (_, w, _) = s.kai.world(&store, &s.world).unwrap();
    let mut frame = s.kai.frame(&store, &w, None).unwrap();
    let view = w.camera(None).unwrap().view(None, 0.0);
    let mut r = s.gpu.renderer().unwrap();
    r.resize([128, 128]);
    let mut draw = |frame: &kai_core::world::Frame, view, quality| {
        assert!(r.render_world(&kai_render::WorldScene { frame, view, quality }).is_empty());
        (r.stats.lamp_updates, r.stats.lamp_bytes)
    };
    assert_eq!(draw(&frame, view, Quality::Draft), (8, 3 * 1024 * 1024));
    let mut turned = view;
    turned.pose *= glam::Mat4::from_rotation_y(0.1);
    assert_eq!(draw(&frame, turned, Quality::Draft).0, 0);
    for i in [0, 9] {
        frame.lights[i].location[2] += 1.0;
    }
    assert_eq!(draw(&frame, view, Quality::Draft).0, 0);
    frame.lights[8].location[2] += 1.0;
    assert_eq!(draw(&frame, view, Quality::Draft).0, 1);
    assert_eq!(draw(&frame, view, Quality::Standard), (8, 12 * 1024 * 1024));
    assert_eq!(draw(&frame, view, Quality::High), (8, 48 * 1024 * 1024));
    let moved = frame.batches[0].owners[0].clone();
    frame.preview_move(&std::collections::HashMap::from([(moved, glam::Mat4::from_translation(glam::Vec3::Y))]));
    assert_eq!(draw(&frame, view, Quality::High).0, 8);
}

// Integrity: INV-023
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_lamp_shadows_follow_the_light_and_stop_at_the_projected_tip() {
    for kind in ["point", "spot"] {
        let s = Set::new();
        let plate = flat_gray(&s);
        let post = s.make("柱", json!({"shape":"box", "size":[0.5,2,0.5]}), json!({}));
        s.edit(json!([{"op":"place","asset_id":plate}, {"op":"place","asset_id":post,"location":[0,1,0]}, above(12.0),
            {"op":"set_environment","environment":{"sun_intensity":0,"sky_intensity":0}}]));
        let mut id = json!("");
        for sign in [1.0f32, -1.0] {
            s.edit(json!([{"op":"set_light","light":{"id":id,"name":"灯","kind":kind,"location":[2.0*sign,4,0],
                "direction":[-2.0*sign,-4,0],"cone_deg":140,"power_w":5000}}]));
            id = call(&s.kai, "world_inspect", json!({"project":"p","world_id":s.world}))["lights"][0]["id"].clone();
            assert!(id.is_string());
            // 灯から柱の上端の外側を通る線は、反対側 2.5 m で床に当たる。
            for q in [Quality::Standard, Quality::Draft, Quality::High, Quality::Standard] {
                let (px, _) = s.draw(256, q);
                let at = |x: f32| {
                    let c = (128.0 + sign * x / 8.23 * 256.0) as u32;
                    mean(&px, 256, c - 2..c + 2, 126..130)[1]
                };
                let (shade, lit, beyond) = (at(-1.25), at(1.25), at(-3.1));
                assert!(lit > 0.002 && beyond > 0.0003 && shade < beyond * 0.15, "{kind} {q:?} {sign}: {shade} {lit} {beyond}");
            }
        }
    }
}

// Integrity: INV-005
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_textures_use_srgb_and_the_right_channels() {
    use kai_core::geom::glb::{self, ExportNode};
    use kai_core::geom::{AlphaMode, Image, Material, Model, Part, Primitive, Texture, Textures, Transform};
    let s = Set::new();
    // 左右で違う色。sRGB の 188 は、光の量で半分
    let img = |l: [u8; 4], r: [u8; 4]| Texture::clamped(Arc::new(Image::new(2, 1, [l, r].concat())));
    let mut textures = Textures { base_color: Some(img([188, 188, 188, 255], [255, 255, 255, 0])), ..Default::default() };
    textures.metallic_roughness = Some(img([0, 255, 0, 255], [0, 255, 0, 255]));
    let mut mesh = Primitive::Plane { size: [4.0, 4.0] }.build().unwrap();
    mesh.uvs1 = vec![];
    let m = Model {
        parts: vec![Part {
            name: "p".into(),
            parent: None,
            object: None,
            mesh,
            material: Material { base_color: [1.0; 4], roughness: 1.0, metallic: 1.0, alpha_mode: AlphaMode::Mask, ..Default::default() },
            textures,
        }],
        warnings: vec![],
    };
    let bytes = glb::write(&[ExportNode { name: "p".into(), parent: None, transform: Transform::default(), model: Some(&m) }]).unwrap();
    let store = s.kai.open_project("p").unwrap();
    std::fs::write(store.path("imports/t.glb").unwrap(), bytes).unwrap();
    let a = call(&s.kai, "asset_import", json!({"project": "p", "path": "imports/t.glb"}));
    assert_eq!(a["revision"]["warnings"], json!([]));
    s.edit(json!([{"op": "place", "asset_id": a["asset_id"]}, above(6.0), {"op": "set_environment", "environment": {"sun_elevation_deg": 60, "sky_intensity": 0, "ground_albedo": [0, 0, 0]}}]));
    let sun = call(&s.kai, "world_inspect", json!({"project": "p", "world_id": s.world}))["light"]["sun_irradiance_kw_m2"][1]
        .as_f64()
        .unwrap() as f32;
    let (px, _) = s.draw(128, Quality::Draft);
    // 画面の幅は 4.11 m
    let (left, right) = (mean(&px, 128, 12..20, 60..68)[1], mean(&px, 128, 108..116, 60..68)[1]);
    let want = 0.5 / std::f32::consts::PI * sun * 60f32.to_radians().sin();
    assert!((0.9..1.15).contains(&(left / want)), "金属 0・粗さ 1・線形で半分の色: {left} / {want}");
    assert!(right < left * 0.05, "右半分は切り抜かれて、暗い空の下が見える: {right}");
}

// Integrity: INV-005
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_normal_maps_lean_the_right_way() {
    use kai_core::geom::terrain::{Ground, Relief, Terrain};
    // 地形の外側は、粗い格子に細かい法線マップを重ねる。向きを間違えると、焼いた法線で明暗が逆になる
    let t = Terrain {
        generator: 1,
        seed: 5,
        size_m: 400.0,
        cells: 16,
        focus: 1.0,
        relief: Relief::Mountains { height_m: 80.0, feature_m: 120.0, valley_m: 0.0, rolling_m: 0.0 },
        surface: kai_core::geom::terrain::Surface { soil: [0.3; 3], rock: [0.3; 3], ..Default::default() },
    };
    let s = Set::new();
    s.edit(json!([{"op": "set_terrain", "terrain": t}, {"op": "set_environment", "environment": {"sun_elevation_deg": 35, "sun_azimuth_deg": 90, "sky_intensity": 0}},
        // 遠くから望遠で見て、高さによる位置のずれを 1 m 未満にする
        {"op": "set_camera", "name": "上", "location": [150, 6000, 0.1], "look_at": [150, 0, 0], "focal_length_mm": 1700}]));
    let (px, _) = s.draw(256, Quality::Draft);
    let g = Ground::new(Some(&t), &[], None).unwrap();
    let sun = kai_core::geom::sky::sun_direction(35.0, 90.0);
    // 画素ごとの明るさと、式から求めた細かい法線での明るさが、同じ向きに変わる
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let wide = 6000.0 * 24.0 / 1700.0;
    for j in (8..248).step_by(4) {
        for i in (8..248).step_by(4) {
            let (x, z) = (150.0 + (i as f32 / 256.0 - 0.5) * wide, (j as f32 / 256.0 - 0.5) * wide);
            a.push(px[j * 256 + i][1]);
            b.push(glam::Vec3::from(g.probe(x, z).normal).dot(sun).max(0.0));
        }
    }
    let n = a.len() as f32;
    let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
    let dot = |p: &[f32], mp: f32, q: &[f32], mq: f32| p.iter().zip(q).map(|(x, y)| (x - mp) * (y - mq)).sum::<f32>();
    let r = dot(&a, ma, &b, mb) / (dot(&a, ma, &a, ma) * dot(&b, mb, &b, mb)).sqrt();
    assert!(r > 0.8, "相関 {r}");
}

// Integrity: INV-005, INV-008
#[test]
#[ignore = "e2e: 実物の Blender と GPU が要る"]
fn e2e_world_agrees_with_cycles_under_the_same_light() {
    let s = Set::new();
    let plate = flat_gray(&s);
    let ball =
        s.make("球", json!({"shape": "sphere", "radius": 1}), json!({"name": "赤", "base_color": [0.6, 0.05, 0.03, 1], "roughness": 0.45}));
    s.edit(json!([{"op": "place", "asset_id": plate}, {"op": "place", "asset_id": ball, "location": [0, 1, 0]},
        {"op": "set_light", "light": {"name": "点", "kind": "point", "location": [-3, 2, 1], "power_w": 2000, "color": [1, 0.6, 0.3]}},
        {"op": "set_light", "light": {"name": "スポット", "kind": "spot", "location": [3, 4, 1], "direction": [0, -1, 0], "power_w": 3000, "cone_deg": 50}},
        {"op": "set_camera", "name": "c", "location": [0, 3, 9], "look_at": [0, 0.6, 0], "focal_length_mm": 35},
        {"op": "set_environment", "environment": {"sun_elevation_deg": 40, "sun_azimuth_deg": 50, "sun_intensity": 0.2, "sky_intensity": 0.5, "haze": {"visibility_km": 1}}}]));
    let store = s.kai.open_project("p").unwrap();
    let p: WorldRenderParams = serde_json::from_value(json!({"world_id": s.world, "width": 480, "height": 270, "samples": 64})).unwrap();
    let j = s.kai.render_world(&store, p, JobOptions::default()).unwrap();
    let j = s.kai.wait_job(&store, &j.id, Duration::from_secs(120)).unwrap();
    let r = j.result.unwrap_or_else(|| panic!("{:?}", j.error));
    let d = &r["difference"];
    let v = |k: &str| d[k].as_f64().unwrap();
    // 影の深度画像と間接光の近似の分は残る。直接光の単位・向き・空の向きが違えば、ここで大きく外れる
    assert!(v("median_abs_ev") < 0.12 && v("bias_ev").abs() < 0.12, "{d}");
    for c in d["regions"].as_array().unwrap() {
        let ratio = c["mean_a"].as_f64().unwrap() / c["mean_b"].as_f64().unwrap();
        assert!((0.8..1.25).contains(&ratio), "{c}");
    }
    assert!(!r["not_same"].as_array().unwrap().is_empty());
    for k in ["path", "kai_path"] {
        assert!(store.path(r[k].as_str().unwrap()).unwrap().is_file());
    }
}

// Integrity: INV-002, INV-008
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_reports_what_does_not_fit_and_keeps_the_work() {
    let s = Set::new();
    let ball = s.make("球", json!({"shape": "sphere", "radius": 1, "segments": 256}), json!({}));
    s.edit(json!([{"op": "place", "asset_id": ball}, above(8.0)]));
    let store = s.kai.open_project("p").unwrap();
    let (_, w, _) = s.kai.world(&store, &s.world).unwrap();
    let frame = s.kai.frame(&store, &w, None).unwrap();
    let mut r = s.gpu.renderer().unwrap();
    r.budget = 100_000;
    r.resize([64, 64]);
    let scene = kai_render::WorldScene { frame: &frame, view: w.camera(None).unwrap().view(None, 0.0), quality: Quality::Standard };
    let problems = r.render_world(&scene);
    assert!(problems.len() == 1 && problems[0].contains("「球」") && problems[0].contains("上限"), "{problems:?}");
    // 余裕ができれば、同じ画面のまま描ける
    r.budget = kai_render::GEOMETRY_BUDGET;
    assert!(r.render_world(&scene).is_empty() && r.stats.triangles > 60_000);
}

// Integrity: INV-009
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_repeats_one_shape_without_copying_it() {
    let s = Set::new();
    let ball = s.make("球", json!({"shape": "sphere", "radius": 0.4, "segments": 64}), json!({}));
    s.edit(json!([{"op": "place", "asset_id": ball}, {"op": "set_camera", "name": "c", "location": [0, 30, 60], "look_at": [0, 0, 0]}]));
    let shot = || call(&s.kai, "world_capture", json!({"project": "p", "world_id": s.world, "width": 320, "height": 180}))["stats"].clone();
    let one = shot();
    s.edit(
        json!([{"op": "set_scatter", "name": "球", "asset_id": ball, "rules": {"size": [200, 200], "spacing_m": 3, "max_count": 2000}}]),
    );
    let many = shot();
    assert_eq!(one["gpu_model_bytes"], many["gpu_model_bytes"]);
    let (all, seen) = (many["instances"].as_u64().unwrap(), many["visible_instances"].as_u64().unwrap());
    assert!(all > 1500 && seen > 100 && seen < all, "視野の外は描かない: {seen} / {all}");
    assert!(many["draws"].as_u64().unwrap() <= 14, "{many}");
    // 画面なしの描画も、保存した同じ世界を使う
    assert_eq!(s.gpu.shader(), Headless::default().shader());
}

// Integrity: INV-009, INV-013
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_golden_scene_is_built_with_tools_alone_and_survives_a_restart() {
    let s = Set::new();
    golden(&s);
    let look = |k: &Kai| call(k, "world_inspect", json!({"project": "p", "world_id": s.world}));
    let v = look(&s.kai);
    assert_eq!(v["warnings"], json!([]));
    assert!(v["scatters"].as_array().unwrap().iter().all(|x| x["placed"].as_u64().unwrap() > 50), "{v}");
    assert!(v["nodes"][0]["ground_gap_m"].as_f64().unwrap().abs() < 0.1 && v["roads"][0]["length_m"].as_f64().unwrap() > 2000.0);
    assert_eq!(look(&Kai::new(s.kai.workspace.clone(), "mcp")), v, "別のプロセスからも同じ世界");
    let shot = |k: &Kai, cam: usize| {
        let o = tools::call(
            k,
            "world_capture",
            json!({"project": "p", "world_id": s.world, "camera_id": v["cameras"][cam]["id"], "width": 640, "height": 360}),
        )
        .unwrap();
        assert_eq!(o.value["warnings"], json!([]));
        o.png.unwrap()
    };
    let a = shot(&s.kai, 0);
    assert_eq!(a, shot(&Kai::new(s.kai.workspace.clone(), "mcp").with_renderer(Arc::new(Headless::default())), 0), "同じ GPU なら同じ絵");
    let img = image::load_from_memory(&a).unwrap().into_rgb8();
    let part = |x: std::ops::Range<u32>, y: std::ops::Range<u32>| {
        let n = (x.len() * y.len()) as f32;
        y.flat_map(|j| x.clone().map(move |i| (i, j)))
            .fold([0.0f32; 3], |s, (i, j)| std::array::from_fn(|k| s[k] + f32::from(img.get_pixel(i, j)[k]) / n))
    };
    let (sky, snow, car) = (part(200..300, 10..40), part(20..90, 200..300), part(330..440, 225..245));
    assert!(sky[2] > sky[0] * 1.2, "空は青い: {sky:?}");
    assert!(snow.iter().all(|c| *c > 110.0) && snow[0] / snow[2] < 1.4, "日なたの雪は明るく、色が偏らない: {snow:?}");
    assert!(car[0] > 1.8 * car[1], "赤い車がある: {car:?}");
}

// Integrity: INV-019
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_reflects_what_is_near_where_it_really_is() {
    let s = Set::new();
    let mirror = s.make(
        "鏡の球",
        json!({"shape": "sphere", "radius": 1, "segments": 128}),
        json!({"base_color": [1, 1, 1, 1], "metallic": 1, "roughness": 0.03}),
    );
    // 光る赤い壁を右に、緑の壁を左の奥に。球の中心から見て左右も上下も前後も対称でない
    let wall = |name: &str, c: [f32; 3]| {
        s.make(name, json!({"shape": "box", "size": [0.2, 2, 3]}), json!({"base_color": [0, 0, 0, 1], "roughness": 1, "emissive": c}))
    };
    let (red, green) = (wall("赤", [1.0, 0.0, 0.0]), wall("緑", [0.0, 1.0, 0.0]));
    s.edit(json!([{"op": "place", "asset_id": mirror}, {"op": "place", "asset_id": red, "location": [3, 0.5, 1]}, {"op": "place", "asset_id": green, "location": [-2.5, -0.5, 2.5]},
        {"op": "set_camera", "name": "c", "location": [0, 0, 8], "look_at": [0, 0, 0], "focal_length_mm": 70},
        {"op": "set_environment", "environment": {"sun_elevation_deg": 40, "sun_intensity": 0, "sky_intensity": 0, "ground_albedo": [0, 0, 0]}}]));
    let view = {
        let store = s.kai.open_project("p").unwrap();
        s.kai.world(&store, &s.world).unwrap().1.camera(None).unwrap().view(None, 0.0)
    };
    use glam::Vec3;
    let hits = |p: Vec3, r: Vec3, c: Vec3, grow: f32| {
        let half = Vec3::new(0.1, 1.0, 1.5) + grow;
        let (a, b) = ((c - half - p) / r, (c + half - p) / r);
        let (near, far) = (a.min(b).max_element(), a.max(b).min_element());
        near < far && far > 0.0
    };
    for q in [Quality::Draft, Quality::Standard, Quality::High] {
        const N: u32 = 256;
        let (px, _) = s.draw(N, q);
        let (mut right, mut sure, mut lit) = (0, 0, 0);
        for j in 0..N {
            for i in 0..N {
                let t = (view.yfov * 0.5).tan();
                let to = |k: u32| (k as f32 + 0.5) / N as f32 * 2.0 - 1.0;
                let d = Vec3::new(to(i) * t, -to(j) * t, -1.0).normalize();
                let eye = Vec3::new(0.0, 0.0, 8.0);
                let b = eye.dot(d);
                let disc = b * b - (64.0 - 1.0);
                let p = eye + d * (-b - disc.max(0.0).sqrt());
                // 輪郭の近くは、1 画素に広い範囲が映るので見ない
                if disc <= 0.0 || p.dot(d) > -0.35 {
                    continue;
                }
                let r = d - p * 2.0 * d.dot(p);
                for (k, c) in [(0, Vec3::new(3.0, 0.5, 1.0)), (1, Vec3::new(-2.5, -0.5, 2.5))] {
                    // 壁の縁から 15 cm 以内は、写しの細かさで決まらない
                    let (inner, outer) = (hits(p, r, c, -0.08), hits(p, r, c, 0.15));
                    if inner == outer {
                        sure += 1;
                        lit += u32::from(inner);
                        right += u32::from((px[(j * N + i) as usize][k] > 0.4) == inner);
                    }
                }
            }
        }
        assert!(lit > 1000, "壁の映る画素が十分にある: {lit}");
        assert!(right as f32 > sure as f32 * 0.985, "{q:?}: 映る位置が合う画素 {right} / {sure}");
    }
}

// Integrity: INV-019
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_reflections_catch_up_one_at_a_time_and_only_when_something_moved() {
    let s = Set::new();
    let ball = s.make("球", json!({"shape": "sphere", "radius": 0.5}), json!({"roughness": 0.1}));
    let dull = s.make("石", json!({"shape": "sphere", "radius": 0.5}), json!({"roughness": 0.9}));
    let huge = s.make("大きな鏡", json!({"shape": "box", "size": [60, 0.1, 60]}), json!({"roughness": 0.1}));
    let mut ops: Vec<Value> = (0..3).map(|i| json!({"op": "place", "asset_id": ball, "location": [i * 2 - 2, 0.5, 0]})).collect();
    ops.push(json!({"op": "place", "asset_id": dull, "location": [0, 0.5, 2]}));
    ops.push(json!({"op": "place", "asset_id": huge, "location": [0, -0.1, 0]}));
    ops.push(json!({"op": "set_camera", "name": "c", "location": [0, 2, 9], "look_at": [0, 0.5, 0], "focal_length_mm": 35}));
    s.edit(json!(ops));
    let store = s.kai.open_project("p").unwrap();
    let (_, w, _) = s.kai.world(&store, &s.world).unwrap();
    let frame = s.kai.frame(&store, &w, None).unwrap();
    let view = w.camera(None).unwrap().view(None, 0.0);
    let mut r = s.gpu.renderer().unwrap();
    r.reflections_per_frame = 1;
    r.resize([320, 180]);
    let mut draw = |frame: &kai_core::world::Frame, view, quality| {
        assert!(r.render_world(&kai_render::WorldScene { frame, view, quality }).is_empty());
        [r.stats.reflections, r.stats.reflections_made, r.stats.reflections_waiting]
    };
    let mut step = |frame: &_, view| draw(frame, view, Quality::Standard);
    assert_eq!([0; 4].map(|_| step(&frame, view)), [[3, 1, 2], [3, 1, 1], [3, 1, 0], [3, 0, 0]], "粗い物と大きすぎる物は持たない");
    let mut turned = view;
    turned.pose *= glam::Mat4::from_rotation_y(0.05);
    assert_eq!(step(&frame, turned), [3, 0, 0], "見る向きを変えるだけなら撮り直さない");
    // 再生を途中で止めた画面は、中身が同じでも毎回新しい番号で描く。撮り直すと、描き直しが終わらなくなる
    let mut again = s.kai.frame(&store, &w, None).unwrap();
    assert!(again.id != frame.id);
    assert_eq!(step(&again, view), [3, 0, 0], "中身が同じなら、番号が変わっても撮り直さない");
    let moved = again.batches.iter().flat_map(|b| &b.owners).next().unwrap().clone();
    again.preview_move(&std::collections::HashMap::from([(moved, glam::Mat4::from_translation(glam::Vec3::new(-2.0, 0.8, 0.0)))]));
    assert_eq!([0; 4].map(|_| step(&again, view)), [[3, 1, 2], [3, 1, 1], [3, 1, 0], [3, 0, 0]], "動いたら、1 枚に 1 つずつ撮り直す");
    // 写しの細かさは標準と同じでも、写る影の細かさが違う
    let high = [0; 4].map(|_| draw(&again, view, Quality::High));
    assert_eq!(high, [[3, 1, 2], [3, 1, 1], [3, 1, 0], [3, 0, 0]], "画質を変えたら、影の細かさに合わせて撮り直す");
}

// Integrity: INV-019
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_reflections_ignore_a_picture_that_is_only_a_backdrop() {
    let s = Set::new();
    let mirror = s.make("鏡", json!({"shape": "sphere", "radius": 1}), json!({"metallic": 1, "roughness": 0.05}));
    let store = s.kai.open_project("p").unwrap();
    // 真っ赤な全周画像
    let red = kai_core::geom::sky::EnvMap { width: 64, height: 32, data: vec![[3.0, 0.0, 0.0]; 64 * 32] };
    std::fs::write(store.path("imports/red.hdr").unwrap(), red.write_hdr()).unwrap();
    let r = call(&s.kai, "world_resource_import", json!({"project": "p", "path": "imports/red.hdr"}));
    let id = r["resource"].as_str().or(r["resource_id"].as_str()).unwrap_or_else(|| panic!("{r}")).to_string();
    let shot = |mode: &str, place: bool| {
        let mut ops = vec![json!({"op": "set_environment", "environment": {"sun_intensity": 0, "hdri": {"resource": id, "mode": mode}}})];
        if place {
            ops.push(json!({"op": "place", "asset_id": mirror}));
            ops.push(json!({"op": "set_camera", "name": "c", "location": [0, 0, 6], "look_at": [0, 0, 0], "focal_length_mm": 50}));
        }
        s.edit(json!(ops));
        let (px, _) = s.draw(128, Quality::Standard);
        (mean(&px, 128, 56..72, 56..72), mean(&px, 128, 0..8, 0..8))
    };
    let (ball, sky) = shot("backdrop", true);
    assert!(sky[0] > 2.0 && sky[2] < 0.1, "背景には見える: {sky:?}");
    assert!(ball[2] > ball[0], "背景だけの画像は映らず、青い空が映る: {ball:?}");
    let (ball, _) = shot("lighting", false);
    assert!(ball[0] > 1.0 && ball[2] < 0.1, "照明に使う画像は映る: {ball:?}");
}

// Integrity: INV-019
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_reflections_show_what_could_not_be_drawn_at_first() {
    let s = Set::new();
    let ball = s.make("球", json!({"shape": "sphere", "radius": 0.5, "segments": 16}), json!({"roughness": 0.1}));
    let heavy = s.make("重い石", json!({"shape": "sphere", "radius": 0.5, "segments": 256}), json!({"roughness": 0.9}));
    s.edit(json!([{"op": "place", "asset_id": ball}, {"op": "place", "asset_id": heavy, "location": [2, 0, 0]},
        {"op": "set_camera", "name": "c", "location": [0, 0, 6], "look_at": [0, 0, 0], "focal_length_mm": 35}]));
    let store = s.kai.open_project("p").unwrap();
    let (_, w, _) = s.kai.world(&store, &s.world).unwrap();
    let frame = s.kai.frame(&store, &w, None).unwrap();
    let scene = kai_render::WorldScene { frame: &frame, view: w.camera(None).unwrap().view(None, 0.0), quality: Quality::Standard };
    let mut r = s.gpu.renderer().unwrap();
    r.resize([320, 180]);
    r.budget = 100_000;
    assert_eq!((r.render_world(&scene).len(), r.stats.reflections_made), (1, 1), "重い石は載らず、球の写しだけができる");
    assert_eq!((r.render_world(&scene).len(), r.stats.reflections_made), (1, 0));
    r.budget = kai_render::GEOMETRY_BUDGET;
    assert_eq!((r.render_world(&scene).len(), r.stats.reflections_made), (0, 1), "石が載ったら、写しにも入れる");
}

// Integrity: INV-005, INV-019
#[test]
#[ignore = "e2e: 実物の Blender と GPU が要る"]
fn e2e_world_reflections_agree_with_cycles() {
    let s = Set::new();
    let plate = flat_gray(&s);
    let ball = s.make(
        "塗装の球",
        json!({"shape": "sphere", "radius": 1, "segments": 96}),
        json!({"base_color": [0.9, 0.9, 0.9, 1], "metallic": 1, "roughness": 0.15}),
    );
    let wall = s.make("壁", json!({"shape": "box", "size": [0.3, 5, 12]}), json!({"base_color": [0.5, 0.06, 0.03, 1], "roughness": 0.9}));
    s.edit(json!([{"op": "place", "asset_id": plate}, {"op": "place", "asset_id": ball, "location": [0, 1.05, 0]},
        {"op": "place", "asset_id": wall, "location": [-3, 2.5, 0]},
        {"op": "set_camera", "name": "c", "location": [0.6, 1.6, 4.2], "look_at": [0, 1, 0], "focal_length_mm": 50},
        {"op": "set_environment", "environment": {"sun_elevation_deg": 40, "sun_azimuth_deg": 60}}]));
    let store = s.kai.open_project("p").unwrap();
    let p: WorldRenderParams = serde_json::from_value(json!({"world_id": s.world, "width": 480, "height": 270, "samples": 64})).unwrap();
    let j = s.kai.render_world(&store, p, JobOptions::default()).unwrap();
    let j = s.kai.wait_job(&store, &j.id, Duration::from_secs(120)).unwrap();
    let r = j.result.unwrap_or_else(|| panic!("{:?}", j.error));
    let d = &r["difference"];
    // 球は画面の中央の列にある。壁と床が映らないと、ここが空の色で明るくなる
    for c in
        d["regions"].as_array().unwrap().iter().filter(|c| c["area"][0].as_f64().unwrap() > 0.2 && c["area"][2].as_f64().unwrap() < 0.8)
    {
        let ratio = c["mean_a"].as_f64().unwrap() / c["mean_b"].as_f64().unwrap();
        assert!((0.85..1.15).contains(&ratio), "{c}");
    }
}

// Integrity: INV-020
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_sky_light_is_blocked_by_as_much_as_the_wall_hides() {
    let s = Set::new();
    let plate = s.make("床", json!({"shape": "box", "size": [80, 1, 80]}), json!({"base_color": [0.5, 0.5, 0.5, 1], "roughness": 1}));
    let wall = s.make("黒い壁", json!({"shape": "box", "size": [1, 40, 80]}), json!({"base_color": [0, 0, 0, 1], "roughness": 1}));
    let store = s.kai.open_project("p").unwrap();
    // どこを見ても同じ明るさの空
    let even = kai_core::geom::sky::EnvMap { width: 64, height: 32, data: vec![[1.0; 3]; 64 * 32] };
    std::fs::write(store.path("imports/even.hdr").unwrap(), even.write_hdr()).unwrap();
    let r = call(&s.kai, "world_resource_import", json!({"project": "p", "path": "imports/even.hdr"}));
    let id = r["resource"].as_str().or(r["resource_id"].as_str()).unwrap().to_string();
    s.edit(json!([{"op": "place", "asset_id": plate, "location": [0, -0.5, 0]}, above(12.0),
        {"op": "set_environment", "environment": {"sun_intensity": 0, "hdri": {"resource": id, "mode": "lighting"}}}]));
    // 画面の幅は 8.23 m。右が +X
    let line = |q| {
        let (px, _) = s.draw(256, q);
        [-3.0f32, 0.0, 3.0].map(|x| {
            let c = (128.0 + x / 8.23 * 256.0) as u32;
            mean(&px, 256, c - 3..c + 3, 125..131)[1]
        })
    };
    let open = [Quality::Standard, Quality::High].map(line);
    // 壁の面は x = -6
    s.edit(json!([{"op": "place", "asset_id": wall, "location": [-6.5, 20, 0]}]));
    for (q, open) in [Quality::Standard, Quality::High].into_iter().zip(open) {
        for ((x, got), before) in [-3.0f32, 0.0, 3.0].into_iter().zip(line(q)).zip(open) {
            // 高さ H の長い壁から d 離れた水平な面が見る空は (1 + cos(atan(H / d))) / 2
            let want = 0.5 + 0.5 * (40.0f32 / (x + 6.0)).atan().cos();
            assert!((got / before - want).abs() < 0.07, "{q:?} {x} m: {} / {want}", got / before);
        }
    }
}

// Integrity: INV-020
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_lit_ground_colours_the_shaded_side() {
    use kai_core::geom::terrain::{Relief, Surface, Terrain};
    let s = Set::new();
    let t = Terrain {
        generator: 1,
        seed: 1,
        size_m: 400.0,
        cells: 16,
        focus: 1.0,
        relief: Relief::Flat,
        surface: Surface { snow: 0.0, soil: [0.7, 0.05, 0.05], rock: [0.7, 0.05, 0.05], ..Default::default() },
    };
    let white = s.make("白い箱", json!({"shape": "box", "size": [2, 2, 2]}), json!({"base_color": [0.8, 0.8, 0.8, 1], "roughness": 1}));
    // 太陽は +Z (奥から手前) の側。-Z の面は日陰になる
    s.edit(json!([{"op": "set_terrain", "terrain": t}, {"op": "place", "asset_id": white, "location": [0, 1, 0]},
        {"op": "set_camera", "name": "c", "location": [0, 1, -8], "look_at": [0, 1, 0], "focal_length_mm": 50},
        {"op": "set_environment", "environment": {"sun_elevation_deg": 60, "sun_azimuth_deg": 0, "ground_albedo": [0.3, 0.3, 0.3]}}]));
    let side = |q| {
        let c = mean(&s.draw(128, q).0, 128, 56..72, 56..72);
        c[0] / c[1]
    };
    let plain = side(Quality::Draft);
    let red = [Quality::Standard, Quality::High].map(side);
    assert!(red.iter().all(|r| *r > plain * 1.4), "赤い地面の照り返しで赤みが増す: {red:?} / {plain}");
    // 地面を撮る目は遠くに置く。その間の霞が、照り返しに混ざってはいけない
    s.edit(json!([{"op": "set_environment", "environment": {"sun_elevation_deg": 60, "sun_azimuth_deg": 0, "ground_albedo": [0.3, 0.3, 0.3], "haze": {"visibility_km": 4}}}]));
    let hazy = side(Quality::Standard);
    assert!((hazy / red[0] - 1.0).abs() < 0.1, "8 m 先の色は、霞があってもほとんど同じ: {hazy} / {}", red[0]);
}

// Integrity: INV-020
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_a_sunlit_wall_colours_the_shade_beside_it() {
    let s = Set::new();
    let plate = flat_gray(&s);
    let wall = |name: &str, c: [f32; 4]| {
        s.make(name, json!({"shape": "box", "size": [0.3, 4, 8]}), json!({"name": name, "base_color": c, "roughness": 1}))
    };
    let (red, black) = (wall("赤", [0.6, 0.03, 0.03, 1.0]), wall("黒", [0.0, 0.0, 0.0, 1.0]));
    let post = s.make("柱", json!({"shape": "box", "size": [1, 2, 1]}), json!({"roughness": 1}));
    // 太陽は +X の側。柱の影が、-X にある壁の方へ伸びる
    let g = s.edit(json!([{"op": "place", "asset_id": plate}, {"op": "place", "asset_id": post, "location": [1, 1, 0]},
        {"op": "place", "asset_id": black, "location": [-2.5, 2, 0]}, above(12.0),
        {"op": "set_environment", "environment": {"sun_elevation_deg": 45, "sun_azimuth_deg": 90}}]));
    let shade = |q| {
        let c = (128.0 - 0.6 / 8.23 * 256.0) as u32;
        let c = mean(&s.draw(256, q).0, 256, c - 3..c + 3, 125..131);
        c[0] / c[2]
    };
    let before = [Quality::Standard, Quality::High].map(shade);
    let node = g["ids"][2].clone();
    s.edit(json!([{"op": "remove", "id": node}, {"op": "place", "asset_id": red, "location": [-2.5, 2, 0]}]));
    for (q, before) in [Quality::Standard, Quality::High].into_iter().zip(before) {
        assert!(shade(q) > before * 1.5, "{q:?}: 日なたの赤い壁の色が影に出る: {} / {before}", shade(q));
    }
}

// Integrity: INV-020
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_sky_light_settles_and_does_not_depend_on_where_the_camera_turns() {
    let s = Set::new();
    let plate = flat_gray(&s);
    let post = s.make("柱", json!({"shape": "box", "size": [1, 3, 1]}), json!({"roughness": 1}));
    s.edit(json!([{"op": "place", "asset_id": plate}, {"op": "place", "asset_id": post, "location": [0, 1.5, 0]},
        {"op": "set_camera", "name": "c", "location": [0, 2, 9], "look_at": [0, 1, 0], "focal_length_mm": 35}]));
    let store = s.kai.open_project("p").unwrap();
    let (_, w, _) = s.kai.world(&store, &s.world).unwrap();
    let mut frame = s.kai.frame(&store, &w, None).unwrap();
    let view = w.camera(None).unwrap().view(None, 0.0);
    let mut r = s.gpu.renderer().unwrap();
    r.reflections_per_frame = 1;
    r.resize([320, 180]);
    let mut draw = |frame: &kai_core::world::Frame, view| {
        assert!(r.render_world(&kai_render::WorldScene { frame, view, quality: Quality::Standard }).is_empty());
        (r.stats.open_made, r.stats.open_waiting)
    };
    let mut settle = |frame: &kai_core::world::Frame, view| (1..60).find(|_| draw(frame, view).1 == 0).expect("いつまでも終わらない");
    assert!(settle(&frame, view) > 3, "少しずつ撮る");
    let mut turned = view;
    turned.pose *= glam::Mat4::from_rotation_y(1.0);
    assert_eq!(settle(&frame, turned), 1);
    assert_eq!(draw(&frame, turned), (0, 0), "見る向きを変えるだけなら撮り直さない");
    let post = frame.batches.iter().find(|b| b.worlds[0].w_axis.y > 1.0).unwrap().owners[0].clone();
    frame.preview_move(&std::collections::HashMap::from([(post, glam::Mat4::from_translation(glam::Vec3::new(2.0, 1.5, 0.0)))]));
    assert!(draw(&frame, view).0 > 0, "物が動いたら撮り直す");
    // 視点が離れたら撮り直す
    while draw(&frame, view).1 > 0 {}
    let mut away = view;
    away.pose.w_axis.x += 30.0;
    assert!(draw(&frame, away).0 > 0);
}

/// 直す前は、GPU を十数個同時に開け閉めすると 60 秒待っても終わらなかった。
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_many_renderers_at_once_do_not_hang() {
    use kai_core::service::{PreviewItem, PreviewRequest};
    let (tx, rx) = std::sync::mpsc::channel();
    for _ in 0..24 {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let parts = kai_core::geom::Primitive::Box { size: [1.0; 3] }.parts(&Default::default()).unwrap();
            let model = Arc::new(kai_core::geom::Model { parts, warnings: vec![] });
            let items = vec![PreviewItem { model, world: glam::Mat4::IDENTITY, material: None }];
            let px = Headless::default().pixels(&PreviewRequest {
                items,
                width: 64,
                height: 64,
                yaw_deg: 0.0,
                pitch_deg: 0.0,
                wireframe: false,
            });
            let _ = tx.send(px.map(|p| p.len()));
        });
    }
    for _ in 0..24 {
        assert_eq!(rx.recv_timeout(Duration::from_secs(60)).expect("GPU が止まりました").unwrap(), 64 * 64 * 4);
    }
}

#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_world_prepares_many_transparent_objects_quickly() {
    let s = Set::new();
    let glass = s.make(
        "ガラス玉",
        json!({"shape": "sphere", "radius": 0.2, "segments": 8}),
        json!({"base_color": [0.2, 0.5, 0.6, 0.4], "alpha_mode": "blend"}),
    );
    s.edit(
        json!([{"op": "set_scatter", "name": "玉", "asset_id": glass, "rules": {"size": [260, 260], "spacing_m": 1.4, "max_count": 20000}},
        {"op": "set_camera", "name": "c", "location": [0, 260, 1], "look_at": [0, 0, 0], "focal_length_mm": 15}]),
    );
    let store = s.kai.open_project("p").unwrap();
    let (_, w, _) = s.kai.world(&store, &s.world).unwrap();
    let frame = s.kai.frame(&store, &w, None).unwrap();
    let view = w.camera(None).unwrap().view(None, 0.0);
    let kai_render::WorldTimes { stats, frames: ms, .. } = s
        .gpu
        .benchmark_world(&WorldRequest { frame: &frame, view, width: 1920, height: 1080, quality: Quality::Draft, linear: false }, 3)
        .unwrap();
    assert!(stats.visible > 15_000 || stats.draws > 15_000, "{stats:?}");
    let cpu = ms.iter().map(|m| m[0]).fold(f64::MAX, f64::min);
    assert!(cpu < 400.0, "命令を作るだけで {cpu:.0} ms かかりました");
}

/// 依頼を 1 件渡し、届いた絵を貯める預かり先。通信はしない。
#[derive(Default)]
struct Desk {
    ask: std::sync::Mutex<Value>,
    got: std::sync::Mutex<(Value, Vec<u8>)>,
}
impl kai_core::relay::Link for Desk {
    fn send(&self, _: &str, r: &kai_core::relay::Request) -> kai_core::Result<(u16, Vec<u8>)> {
        let mut got = self.got.lock().unwrap();
        let last = r.path.rsplit('/').next().unwrap_or("");
        let v = match (r.method, last) {
            ("POST", "poll") => json!({"taken": *self.ask.lock().unwrap(), "stopped": [], "waiting": []}),
            ("GET", "state") => json!({"window": true, "shelf_ready": true}),
            ("PUT", n) if r.path.contains("/asks/") && n.len() < 4 => {
                got.1.extend_from_slice(r.body);
                json!({})
            }
            ("PUT", _) if r.path.contains("/asks/") => {
                got.0 = serde_json::from_slice(r.body).unwrap();
                json!({})
            }
            _ => json!({}),
        };
        Ok((200, v.to_string().into_bytes()))
    }
    fn load(&self) -> kai_core::Result<Option<kai_core::relay::Config>> {
        Ok(Some(serde_json::from_value(json!({"url": "https://kai.test", "key": "0".repeat(64)})).unwrap()))
    }
    fn save(&self, _: Option<&kai_core::relay::Config>) -> kai_core::Result<()> {
        unreachable!()
    }
}

/// スマホからの依頼を本物の描画で描く。横長は、PC で撮る静止画と同じ絵。縦長は、同じ向きを縦に構えた絵。
// Integrity: INV-021
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_a_picture_asked_from_the_phone_is_what_the_camera_sees() {
    let s = Set::new();
    let ball = s.make("球", json!({"shape": "sphere", "radius": 1.0}), json!({"name": "赤", "base_color": [0.8, 0.05, 0.05, 1]}));
    s.edit(json!([{"op": "place", "asset_id": ball, "location": [0, 1, 0]},
        {"op": "set_camera", "name": "前", "location": [0, 1, 9], "look_at": [0, 1, 0], "focal_length_mm": 35}]));
    let (desk, store) = (Arc::new(Desk::default()), s.kai.open_project("p").unwrap());
    let ui = Kai::new(s.kai.workspace.clone(), "ui").with_renderer(s.gpu.clone()).with_link(desk.clone());
    let seen = ui.world(&store, &s.world).unwrap().0;
    let up = ui.send_world(&store, &seen, None).unwrap()["shelf_id"].clone();
    let ask = |n: u32, shape: &str| {
        *desk.ask.lock().unwrap() = json!([{"id": format!("ask_{n:032x}"), "up": up, "place": 0, "shape": shape, "quality": "standard"}]);
        *desk.got.lock().unwrap() = Default::default();
        while ui.serve_asks(&[]).unwrap()["active"] == true {
            std::thread::sleep(Duration::from_millis(50));
        }
        let (about, png) = desk.got.lock().unwrap().clone();
        assert_eq!(about["digest"], kai_core::store::sha256(&png), "{about}");
        png
    };
    let p = json!({"project": "p", "world_id": s.world, "width": 1920, "height": 1080, "quality": "standard"});
    let still = call(&s.kai, "world_capture", p)["path"].as_str().unwrap().to_string();
    assert!(ask(1, "wide") == std::fs::read(store.path(&still).unwrap()).unwrap(), "PC で撮った静止画と違います");

    let tall = image::load_from_memory(&ask(2, "tall")).unwrap().to_rgb8();
    assert_eq!(tall.dimensions(), (1080, 1920));
    let red = |x: u32, y: u32| {
        let p = tall.get_pixel(x, y).0;
        p[0] > 60 && p[0] > p[2].saturating_mul(2)
    };
    let (w, h) = ((0..1080).filter(|x| red(*x, 960)).count() as f32, (0..1920).filter(|y| red(540, *y)).count() as f32);
    // 縦の画角は 35 mm の横の画角。球 (直径 2 m、9 m 先) が画面の高さに占める割合から、写る大きさを求める
    let c = ui.world(&store, &s.world).unwrap().1.cameras[0].clone();
    let want = 1920.0 / ((c.yfov() * 0.5).tan() * 16.0 / 9.0) * (1.0f32 / 9.0).asin().tan();
    assert!((w - want).abs() < want * 0.04 && (h - want).abs() < want * 0.12, "幅 {w}・高さ {h}、計算では {want}");
}

// Integrity: INV-005, INV-008
#[test]
#[ignore = "e2e: 実物の Blender が要る"]
fn e2e_world_cycles_focus_changes_the_edge_on_the_same_camera() {
    let s = Set::new();
    let panel = s.make(
        "発光板",
        json!({"shape": "box", "size": [1, 2, 0.02]}),
        json!({"base_color": [0, 0, 0, 1], "emissive": [1, 1, 1], "roughness": 1}),
    );
    s.edit(json!([
        {"op": "place", "asset_id": panel, "location": [0.5, 0, -0.01]},
        {"op": "set_camera", "name": "正面", "location": [0, 0, 4], "focal_length_mm": 100, "sensor_height_mm": 24},
        {"op": "set_environment", "environment": {"sun_intensity": 0, "sky_intensity": 0, "exposure_ev": 0}}
    ]));
    let store = s.kai.open_project("p").unwrap();
    // 光軸 x = 96 が板の端。カメラの 4 m 先にある。ピントを 1 m に送ると境界が広がる。
    let contrast = |focus| {
        let p: WorldRenderParams = serde_json::from_value(json!({
            "world_id": s.world, "width": 192, "height": 128, "samples": 32, "cpu": true,
            "lens": {"f_stop": 1.0, "focus_distance_m": focus, "aperture_blades": 6}
        }))
        .unwrap();
        let job = s.kai.render_world(&store, p, JobOptions::default()).unwrap();
        let job = s.kai.wait_job(&store, &job.id, Duration::from_secs(120)).unwrap();
        let r = job.result.unwrap_or_else(|| panic!("{:?}", job.error));
        assert_eq!(r["device"], "CPU");
        assert_eq!(r["generation"], 2);
        assert_eq!(r["lens"]["focus_distance_m"], focus);
        let bytes = std::fs::read(store.path(r["path"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(r["png_bits_per_channel"], 16);
        assert_eq!(bytes[24], 16);
        let img = kai_core::geom::Image::decode(&bytes, 192 * 128 * 4).unwrap();
        assert_eq!((img.width, img.height), (192, 128));
        let mean = |x: usize| (32..96).map(|y| img.rgba[4 * (y * 192 + x)] as f32).sum::<f32>() / 64.0;
        mean(99) - mean(92)
    };
    let sharp = contrast(4.0);
    let soft = contrast(1.0);
    assert!(sharp > 150.0 && soft.abs() < sharp * 0.6, "合焦 {sharp}, 手前に送った後 {soft}");
}

// Integrity: INV-005
#[test]
#[ignore = "e2e: GPU"]
fn e2e_glass_preview_reveals_the_iris() {
    use kai_geom::{Material, Model, Primitive};
    let gpu = Headless::default();
    let iris = Material { base_color: [0.0, 0.0, 0.0, 1.0], emissive: [0.85, 0.0, 0.0], ..Default::default() };
    let shell = Material { base_color: [1.0; 4], roughness: 0.5, ..Default::default() };
    let mut parts = Primitive::Sphere { radius: 1.0, segments: 32 }.parts(&shell).unwrap();
    parts.extend(Primitive::Sphere { radius: 0.85, segments: 32 }.parts(&iris).unwrap());
    let mut model = Model { parts, ..Default::default() };
    let draw = |m: &Model| {
        let png = gpu.four_views(m, 128, [[0.0, 0.0], [90.0, 0.0], [180.0, 0.0], [-90.0, 0.0]], false).unwrap();
        image::load_from_memory(&png).unwrap().into_rgb8()
    };
    let opaque = draw(&model);
    model.parts[0].material.transmission = Some(1.0);
    let glass = draw(&model);
    model.parts.reverse();
    assert!(glass == draw(&model), "部品の列挙順で虹彩の見え方が変わりました");
    for (x, y) in [(64, 64), (192, 64), (64, 192), (192, 192)] {
        let red = |image: &image::RgbImage| {
            let [r, g, _] = image.get_pixel(x, y).0;
            i32::from(r) - i32::from(g)
        };
        assert!(red(&glass) > red(&opaque) + 60, "opaque {:?}, glass {:?}", opaque.get_pixel(x, y), glass.get_pixel(x, y));
    }
}
