//! 空・地形・道路・散布・テクスチャ。

use glam::{Vec2, Vec3};
use kai_geom::glb::{self, ExportCamera, ExportNode};
use kai_geom::scatter::{Along, Rules, Side, poisson};
use kai_geom::sky::{EnvMap, Sky, brdf_table, direction, shade_sh, sun_at, sun_direction};
use kai_geom::terrain::{Ground, Relief, Road, Surface, Terrain};
use kai_geom::{AlphaMode, Image, Material, Model, Part, Primitive, Texture, Textures, Transform, measure, nature, validate};
use std::sync::Arc;

fn mountains(seed: u32) -> Terrain {
    Terrain {
        generator: 1,
        seed,
        size_m: 1200.0,
        cells: 64,
        focus: 0.2,
        relief: Relief::Mountains { height_m: 300.0, feature_m: 400.0, valley_m: 25.0, rolling_m: 4.0 },
        surface: Surface { snow: 0.7, ..Default::default() },
    }
}
fn road() -> Road {
    Road {
        points: vec![[0.0, -500.0], [15.0, -150.0], [-20.0, 100.0], [10.0, 500.0]],
        width_m: 7.0,
        shoulder_m: 10.0,
        snow: 0.5,
        markings: true,
    }
}
fn rules() -> Rules {
    serde_json::from_str(
        r#"{"seed": 5, "size": [400, 400], "spacing_m": 6, "slope_deg": [0, 30], "road_distance_m": [5, 150], "clump": 0.4}"#,
    )
    .unwrap()
}
/// 数学ライブラリの最後の 1 桁の差に左右されないよう、1 mm に丸めて混ぜる。
fn digest(v: impl Iterator<Item = f32>) -> u32 {
    v.fold(17, |h, x| kai_geom::noise::hash(h ^ (x * 1000.0).round() as i32 as u32))
}

// Integrity: INV-014
#[test]
fn the_same_seed_gives_the_same_ground_and_placement() {
    let make = |seed| {
        let g = Ground::new(Some(&mountains(seed)), &[road()], None).unwrap();
        let heights: Vec<f32> = (0..40)
            .flat_map(|i| (0..40).map(move |j| (i, j)))
            .map(|(i, j)| g.height(i as f32 * 25.0 - 500.0, j as f32 * 25.0 - 500.0))
            .collect();
        let placed = rules().place(&g).unwrap();
        (digest(heights.into_iter()), digest(placed.iter().flat_map(|t| t.translation)), placed.len())
    };
    assert_eq!(make(3), make(3));
    assert_ne!(make(3).0, make(4).0);
    // 計算を変えたら、番号 (generator) を増やして古い計算を残す。この値を書き換えて済ませない
    assert_eq!(make(3), (GOLDEN.0, GOLDEN.1, GOLDEN.2));
}
const GOLDEN: (u32, u32, usize) = (4_054_921_429, 3_692_381_598, 1441);

#[test]
fn an_unknown_generator_is_refused_instead_of_approximated() {
    let e = Ground::new(Some(&Terrain { generator: 2, ..mountains(1) }), &[], None).err().unwrap();
    assert_eq!(e.code, "unsupported");
}

#[test]
fn the_road_is_flat_across_and_the_terrain_never_covers_it() {
    let g = Ground::new(Some(&mountains(3)), &[road()], None).unwrap();
    let model = g.build().unwrap();
    let terrain = Model { parts: model.parts.iter().filter(|p| p.name.starts_with("地形")).cloned().collect(), warnings: vec![] };
    let path = &g.paths[0];
    for i in 0..60 {
        let (c, d) = path.at(20.0 + i as f32 * 15.0);
        for side in [-3.4, 0.0, 3.4] {
            let p = Vec2::new(c.x, c.z) + Vec2::new(-d.y, d.x) * side;
            let probe = g.probe(p.x, p.y);
            assert_eq!(probe.road, Some(0));
            assert!((probe.height_m - c.y).abs() < 0.05, "{} {}", probe.height_m, c.y);
            // 描く三角形も、舗装の上には出ない
            let hit = kai_geom::pick::raycast(&terrain, glam::Mat4::IDENTITY, Vec3::new(p.x, 2000.0, p.y), Vec3::NEG_Y).unwrap();
            assert!(2000.0 - hit < probe.height_m - 0.02, "s={i} side={side} terrain={} road={}", 2000.0 - hit, probe.height_m);
        }
    }
    assert!(path.max_grade_percent() < 15.0);
    let checks = validate(&measure(&model));
    assert!(checks.iter().all(|c| c.status == kai_geom::CheckStatus::Pass), "{checks:?}");
}

#[test]
fn slopes_and_height_maps_have_the_stated_values() {
    let base = Terrain { relief: Relief::Slope { grade_percent: 10.0, direction_deg: 90.0 }, ..mountains(0) };
    let g = Ground::new(Some(&base), &[], None).unwrap();
    assert!((g.height(100.0, 37.0) - 10.0).abs() < 1e-3);
    assert!((g.probe(0.0, 0.0).slope_deg - 5.7106).abs() < 1e-2);
    let mut png = std::io::Cursor::new(Vec::new());
    let px: Vec<u8> = [0u16, 65535, 0, 65535].iter().flat_map(|v| v.to_ne_bytes()).collect();
    image::write_buffer_with_format(&mut png, &px, 2, 2, image::ExtendedColorType::L16, image::ImageFormat::Png).unwrap();
    let map = kai_geom::terrain::HeightMap::read(png.get_ref()).unwrap();
    let t = Terrain { relief: Relief::HeightMap { resource: "x".into(), low_m: -5.0, high_m: 15.0 }, ..mountains(0) };
    let g = Ground::new(Some(&t), &[], Some(map)).unwrap();
    assert!(
        (g.height(-600.0, 0.0) + 5.0).abs() < 1e-3
            && (g.height(600.0, 0.0) - 15.0).abs() < 1e-3
            && (g.height(0.0, 80.0) - 5.0).abs() < 1e-3
    );
    assert!(Ground::new(Some(&t), &[], None).is_err());
}

#[test]
fn poisson_points_keep_their_distance_and_fill_the_area() {
    let (size, r) = (Vec2::new(60.0, 40.0), 2.0);
    let p = poisson(size, r, 9);
    for (i, a) in p.iter().enumerate() {
        assert!(a.x >= 0.0 && a.y >= 0.0 && a.x < size.x && a.y < size.y);
        assert!(p[..i].iter().all(|b| a.distance(*b) >= r * 0.9999));
    }
    // すき間 (どの点からも 2r より遠い所) が無い
    for i in 0..60 {
        for j in 0..40 {
            let q = Vec2::new(i as f32 + 0.5, j as f32 + 0.5);
            assert!(p.iter().any(|a| a.distance(q) < 2.0 * r), "{q}");
        }
    }
}

#[test]
fn scattering_respects_slope_road_distance_and_limits() {
    let g = Ground::new(Some(&mountains(3)), &[road()], None).unwrap();
    let r = rules();
    let all = r.place(&g).unwrap();
    assert!(all.len() > 200);
    for t in &all {
        let [x, y, z] = t.translation;
        assert!((y - g.height(x, z)).abs() < 1e-3);
        assert!(g.probe(x, z).slope_deg <= 30.0 && g.road_distance(x, z) >= 4.99);
    }
    assert_eq!(Rules { max_count: 50, ..r.clone() }.place(&g).unwrap().len(), 50);
    let along = Rules {
        along_road: Some(Along { road: 0, offset_m: 1.0, side: Side::Both }),
        size: [2000.0, 2000.0],
        spacing_m: 20.0,
        ..r.clone()
    };
    let poles = along.place(&g).unwrap();
    assert!(poles.len() >= 98 && poles.iter().all(|t| (g.road_distance(t.translation[0], t.translation[2]) - 1.0).abs() < 0.1));
    assert!(Rules { spacing_m: 0.05, size: [20_000.0, 20_000.0], ..r.clone() }.place(&g).is_err());
    assert!(Rules { along_road: Some(Along { road: 4, offset_m: 1.0, side: Side::Left }), ..r }.place(&g).is_err());
}

fn sky(elevation: f32) -> Sky {
    Sky { sun_elevation_deg: elevation, sun_azimuth_deg: 30.0, aerosol: 1.0, ground_albedo: [0.3; 3], altitude_m: 0.0 }
}

#[test]
fn the_sky_behaves_like_a_clear_sky() {
    let (noon, sun) = sky(60.0).compute(128);
    let up = noon.sample(Vec3::Y);
    assert!(up.z > up.y && up.y > up.x, "天頂は青い: {up}");
    // 快晴の正午: 直達 0.7〜1.1 kW/m²、空からの散乱はその 1〜3 割
    let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let (direct, diffuse) = (lum(sun.irradiance), lum(noon.irradiance_up()));
    assert!((0.7..1.2).contains(&direct), "{direct}");
    assert!((0.08..0.35).contains(&(diffuse / direct)), "{diffuse} / {direct}");
    let (dusk, low) = sky(2.0).compute(128);
    assert!(low.irradiance[0] > 2.0 * low.irradiance[2], "夕方の太陽は赤い: {:?}", low.irradiance);
    assert!(lum(dusk.irradiance_up()) < diffuse * 0.5);
    let (night, none) = sky(-10.0).compute(64);
    assert_eq!(none.irradiance, [0.0; 3]);
    assert!(lum(night.irradiance_up()) < 1.0e-3 && night.data.iter().flatten().all(|v| v.is_finite() && *v >= 0.0));
    // 太陽の側が、反対側より明るい
    let d = sun_direction(20.0, 30.0);
    let (e, _) = sky(20.0).compute(128);
    assert!(e.sample(d).y > 2.0 * e.sample(Vec3::new(-d.x, d.y, -d.z)).y);
}

#[test]
fn the_sun_follows_the_clock() {
    // 東京の夏至の南中は約 77.7 度、冬至は約 30.9 度
    assert!((sun_at(35.68, 172, 12.0)[0] - 77.7).abs() < 0.3);
    let [e, a] = sun_at(35.68, 355, 12.0);
    assert!((e - 30.9).abs() < 0.3 && a.abs() < 0.5, "{e} {a}");
    assert!(sun_at(35.68, 80, 9.0)[1] > 0.0, "午前は東");
    assert!(sun_at(35.68, 80, 0.0)[0] < 0.0);
}

#[test]
fn a_uniform_environment_lights_evenly_and_keeps_energy() {
    let e = EnvMap { width: 64, height: 32, data: vec![[0.5, 1.0, 2.0]; 64 * 32] };
    let l = e.lighting(5);
    for d in [Vec3::X, Vec3::Y, Vec3::NEG_Y, Vec3::new(0.6, 0.0, -0.8)] {
        assert!((shade_sh(&l.sh, d) - Vec3::new(0.5, 1.0, 2.0)).abs().max_element() < 0.01);
        assert!(l.specular.iter().all(|m| (m.sample(d) - Vec3::new(0.5, 1.0, 2.0)).abs().max_element() < 1e-3));
    }
    // 上向きの面: 半球の余弦の重みの和は π
    assert!((e.irradiance_up()[1] - std::f32::consts::PI).abs() < 0.01);
    // なめらかな面は入った光をほぼすべて返し、粗い面は多重反射の分だけ少ない
    let t = brdf_table(32);
    let sum = |i: usize, j: usize| t[j * 32 + i][0] + t[j * 32 + i][1];
    assert!(sum(28, 1) > 0.98 && (0.4..0.95).contains(&sum(16, 31)));
    assert!(t.iter().all(|v| v[0] + v[1] <= 1.01));
}

#[test]
fn hdr_files_round_trip_and_broken_ones_are_refused() {
    let (e, _) = sky(30.0).compute(64);
    let back = EnvMap::read_hdr(&e.write_hdr(), 8192).unwrap();
    for (a, b) in e.data.iter().zip(&back.data) {
        let m = a.iter().fold(0.0f32, |x, y| x.max(*y));
        assert!((0..3).all(|k| (a[k] - b[k]).abs() <= m * 0.012), "{a:?} {b:?}");
    }
    let d = direction(0.3, 0.4);
    assert!((e.rotated(90.0).sample(d) - e.sample(Vec3::new(d.z, d.y, -d.x))).abs().max_element() < 0.02);
    assert!(EnvMap::read_hdr(&e.write_hdr(), 32).is_err());
    assert!(EnvMap::read_hdr(&e.write_hdr()[..200], 8192).is_err());
    assert!(EnvMap::read_hdr(b"not an image", 8192).is_err());
}

#[test]
fn natural_models_are_sound() {
    for (name, parts) in [("木", nature::conifer(9.0, 4, 0.7)), ("岩", nature::rock([2.0, 1.2, 1.6], 4, 0.6))] {
        let m = Model { parts, warnings: vec![] };
        let x = measure(&m);
        assert!(validate(&x).iter().all(|c| c.status == kai_geom::CheckStatus::Pass), "{name} {x:?}");
        assert!(x.triangles < 12_000, "{name} {}", x.triangles);
    }
    let x = measure(&Model { parts: nature::conifer(9.0, 4, 0.0), warnings: vec![] });
    assert!((x.size[1] - 9.0).abs() < 0.9 && x.bounds.unwrap().min[1].abs() < 0.8, "{:?}", x.bounds);
}

fn textured() -> Model {
    let img = Arc::new(Image::new(2, 2, vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 9, 9, 9, 255]));
    let mut mesh = Primitive::Box { size: [1.0; 3] }.build().unwrap();
    mesh.uvs1 = mesh.uvs.iter().map(|u| [u[0] * 3.0, u[1]]).collect();
    let t = Texture::new(img);
    Model {
        parts: vec![Part {
            name: "箱".into(),
            parent: None,
            object: None,
            mesh,
            material: Material { alpha_mode: AlphaMode::Mask, clearcoat: 0.5, clearcoat_roughness: 0.25, ..Default::default() },
            textures: Textures {
                base_color: Some(t.clone()),
                normal: Some(Texture { uv1: true, strength: 0.5, ..t.clone() }),
                metallic_roughness: Some(t.clone()),
                occlusion: Some(Texture { strength: 0.75, ..t.clone() }),
                emissive: Some(Texture::clamped(t.image)),
            },
        }],
        warnings: vec![],
    }
}

// Integrity: INV-005
#[test]
fn textures_and_coat_survive_a_glb_round_trip() {
    let m = textured();
    let node = |x: f32| ExportNode {
        name: format!("n{x}"),
        parent: None,
        transform: Transform { translation: [x, 0.0, 0.0], ..Default::default() },
        model: Some(&m),
    };
    let cam = ExportCamera { name: "c".into(), transform: Transform::default(), yfov: 0.7, znear: 0.1 };
    let one = glb::write(&[node(0.0)]).unwrap();
    let many = glb::write_with(&(0..50).map(|i| node(i as f32)).collect::<Vec<_>>(), &[cam]).unwrap();
    assert!(many.len() < one.len() + 9000, "同じモデルの形状と画像は 1 度だけ書く: {} {}", one.len(), many.len());
    let back = glb::read(&one).unwrap();
    assert!(back.warnings.is_empty(), "{:?}", back.warnings);
    let (a, b) = (&m.parts[0], &back.parts[0]);
    assert_eq!(a.material, b.material);
    assert_eq!(a.mesh, b.mesh);
    for (x, y) in a.textures.all().iter().zip(b.textures.all()) {
        let (x, y) = (x.as_ref().unwrap(), y.as_ref().unwrap());
        assert_eq!((&x.image.rgba, x.uv1, x.wrap, x.strength), (&y.image.rgba, y.uv1, y.wrap, y.strength));
    }
    assert_eq!(glb::read(&many).unwrap().parts.len(), 50);
}

// Integrity: INV-005
#[test]
fn a_broken_texture_is_reported_and_does_not_lose_the_shape() {
    let mut bytes =
        glb::write(&[ExportNode { name: "n".into(), parent: None, transform: Transform::default(), model: Some(&textured()) }]).unwrap();
    let at = bytes.windows(8).position(|w| w == b"\x89PNG\r\n\x1a\n").unwrap();
    // 幅だけを大きく偽る。展開する前に断らなければならない
    let mut huge = bytes.clone();
    huge[at + 16..at + 20].copy_from_slice(&100_000u32.to_be_bytes());
    bytes[at + 40..at + 60].fill(0xff);
    for b in [bytes, huge] {
        let m = glb::read(&b).unwrap();
        assert!(m.parts[0].textures.is_empty());
        assert!(m.warnings.iter().any(|w| w.contains("テクスチャ画像 0 を使いません")), "{:?}", m.warnings);
    }
}

/// 3 波長の答えを sRGB に直す係数を、等色関数から求め直す (docs/research/light-and-material.md の実験 1)。
#[test]
fn sky_colours_follow_from_the_colour_matching_functions() {
    use kai_geom::sky::{SOLAR, SOLAR_SKY};
    // Wyman ほか 2013 の近似
    let g = |x: f64, m: f64, a: f64, b: f64| (-0.5 * ((x - m) * if x < m { a } else { b }).powi(2)).exp();
    let cie = |l: f64| {
        [
            0.362 * g(l, 442.0, 0.0624, 0.0374) + 1.056 * g(l, 599.8, 0.0264, 0.0323) - 0.065 * g(l, 501.1, 0.0490, 0.0382),
            0.821 * g(l, 568.8, 0.0213, 0.0247) + 0.286 * g(l, 530.9, 0.0613, 0.0322),
            1.217 * g(l, 437.0, 0.0845, 0.0278) + 0.681 * g(l, 459.0, 0.0385, 0.0725),
        ]
    };
    let rgb = [[3.2406, -1.5372, -0.4986], [-0.9689, 1.8758, 0.0415], [0.0557, -0.2040, 1.0570]];
    let sun = |l: f64| l.powi(-5) / ((1.4388e7 / (l * 5778.0)).exp() - 1.0);
    let waves = [680.0, 550.0, 440.0];
    let factor = |power: i32| -> [f64; 3] {
        std::array::from_fn(|k| {
            (380..=780)
                .map(f64::from)
                .map(|l| (0..3).map(|j| rgb[k][j] * cie(l)[j]).sum::<f64>() * sun(l) / sun(waves[k]) * (l / waves[k]).powi(power))
                .sum()
        })
    };
    let (sky, direct) = (factor(-3), factor(0));
    // 大気の外の太陽の分光放射照度 (Bruneton の値) の比
    let solar = [1.474, 1.8504, 1.91198];
    let scale = 1.361 / [0.2126, 0.7152, 0.0722].iter().zip(solar.iter().zip(&direct)).map(|(w, (s, d))| w * s * d).sum::<f64>();
    for k in 0..3 {
        assert!((solar[k] * direct[k] * scale / SOLAR[k] - 1.0).abs() < 0.01, "{k}");
        assert!((solar[k] * sky[k] * scale / SOLAR_SKY[k] - 1.0).abs() < 0.01, "{k}");
    }
}

// Integrity: INV-025
#[test]
fn marked_height_matches_a_vertical_ray_on_both_diagonals() {
    use kai_geom::{
        impact::{Impact, Preset, deform},
        pick,
    };
    let terrain = Terrain {
        generator: 2,
        seed: 1,
        size_m: 10.,
        cells: 32,
        focus: 0.13,
        relief: Relief::Slope { grade_percent: 25., direction_deg: 90. },
        surface: Surface::default(),
    };
    let g = Ground::new(Some(&terrain), &[], None).unwrap();
    let mut model = g.build().unwrap();
    assert_eq!(model.parts[0].textures.normal, model.parts[1].textures.normal);
    let hit = Impact {
        time_s: 0.5,
        point_m: [0.; 3],
        normal: Vec3::new(-0.25, 1., 0.).normalize().into(),
        speed_m_s: 1.,
        depth_m: 0.04,
        radius_m: 0.3,
        seed: 2,
        wind_m_s: [0.; 3],
        particles: 0,
        preset: Preset::Snow,
    };
    assert!(deform(&mut model, &[hit], 0.6));
    for i in -10..=10 {
        for j in -10..=10 {
            let (x, z) = (i as f32 * 0.023 + 0.007, j as f32 * 0.019 - 0.005);
            let y = terrain.marked_height(x, z, &[&hit]).unwrap();
            let h = pick::raycast(&model, glam::Mat4::IDENTITY, Vec3::new(x, 2., z), Vec3::NEG_Y).unwrap();
            assert!((2. - h - y).abs() < 1e-5, "{x} {z} {y} {h}");
        }
    }
    assert!(terrain.marked_height(5.1, 0., &[&hit]).is_none());
}
