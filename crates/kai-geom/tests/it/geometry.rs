use glam::{Mat4, Vec3};
use kai_geom::*;

fn model(p: Primitive) -> Model {
    Model {
        parts: vec![Part {
            name: "p".into(),
            parent: None,
            object: None,
            mesh: p.build().unwrap(),
            material: Material::default(),
            textures: Default::default(),
        }],
        warnings: vec![],
    }
}

// Integrity: INV-005
#[test]
fn primitives_match_requested_dimensions() {
    for p in [
        Primitive::Box { size: [4.2, 1.4, 1.8] },
        Primitive::Sphere { radius: 0.35, segments: 48 },
        Primitive::Cylinder { radius: 0.33, height: 0.2, segments: 32 },
        Primitive::Plane { size: [10.0, 6.0] },
    ] {
        let m = measure(&model(p));
        let want = p.nominal_size();
        for i in 0..3 {
            assert!((m.size[i] - want[i]).abs() <= 1e-6 * want[i].max(1.0), "{p:?}: {:?}", m.size);
        }
        assert!(validate(&m).iter().all(|c| c.status == CheckStatus::Pass), "{p:?}: {:?}", validate(&m));
    }
}

#[test]
fn area_and_volume_match_theory() {
    let b = measure(&model(Primitive::Box { size: [2.0, 3.0, 4.0] }));
    assert!((b.area - 52.0).abs() < 1e-6 && (b.volume.unwrap() - 24.0).abs() < 1e-6);
    let s = measure(&model(Primitive::Sphere { radius: 1.0, segments: 256 }));
    let pi = std::f64::consts::PI;
    assert!((s.area / (4.0 * pi) - 1.0).abs() < 1e-3, "{}", s.area);
    assert!((s.volume.unwrap() / (4.0 / 3.0 * pi) - 1.0).abs() < 1e-3);
    let c = measure(&model(Primitive::Cylinder { radius: 1.0, height: 2.0, segments: 256 }));
    assert!((c.volume.unwrap() / (2.0 * pi) - 1.0).abs() < 1e-3);
    // 開いた形に体積を付けない
    assert_eq!(measure(&model(Primitive::Plane { size: [1.0, 1.0] })).volume, None);
}

#[test]
fn normals_point_outward_and_agree_with_winding() {
    for p in [
        Primitive::Box { size: [1.0; 3] },
        Primitive::Sphere { radius: 1.0, segments: 16 },
        Primitive::Cylinder { radius: 1.0, height: 1.0, segments: 16 },
    ] {
        let m = p.build().unwrap();
        for t in m.indices.as_chunks::<3>().0 {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(m.positions[i as usize]));
            let face = (b - a).cross(c - a);
            assert!(face.dot((a + b + c) / 3.0) > 0.0, "{p:?}");
            assert!(face.dot(Vec3::from(m.normals[t[0] as usize])) > 0.0, "{p:?}");
        }
    }
}

// Integrity: INV-008
#[test]
fn broken_geometry_is_reported_and_unverified_is_not_pass() {
    let mut m = model(Primitive::Box { size: [1.0; 3] });
    m.parts[0].mesh.positions[0][1] = f32::NAN;
    m.parts[0].mesh.indices.extend([0, 1, 999, 5, 5, 6]);
    let r = measure(&m);
    assert_eq!((r.non_finite_vertices, r.invalid_indices, r.degenerate_triangles), (1, 1, 1));
    assert_eq!(r.volume, None);
    assert_eq!(overall(&validate(&r)), CheckStatus::Fail);
    let pass = Check::new("a", "a", true, String::new());
    assert_eq!(overall(&[pass.clone(), Check::unverified("b", "b", "未計測")]), CheckStatus::Unverified);
    assert_eq!(overall(&[]), CheckStatus::Unverified);
    assert_eq!(overall(&[pass]), CheckStatus::Pass);
}

#[test]
fn invalid_parameters_are_rejected() {
    for p in [
        Primitive::Box { size: [0.0, 1.0, 1.0] },
        Primitive::Box { size: [f32::NAN, 1.0, 1.0] },
        Primitive::Sphere { radius: -1.0, segments: 16 },
        Primitive::Sphere { radius: 1.0, segments: 1_000_000 },
        Primitive::Cylinder { radius: 1.0, height: f32::INFINITY, segments: 16 },
    ] {
        assert_eq!(p.build().unwrap_err().code, "invalid_argument");
    }
}

#[test]
fn euler_round_trip_and_animation() {
    let mut t = Transform::default();
    t.set_euler_deg([20.0, -35.0, 50.0]);
    for (a, b) in t.euler_deg().iter().zip([20.0, -35.0, 50.0]) {
        assert!((a - b).abs() < 1e-3);
    }
    let mut end = Transform { translation: [2.0, 0.0, 0.0], scale: [3.0; 3], ..Default::default() };
    end.set_euler_deg([0.0, 90.0, 0.0]);
    let key = |time, transform| Keyframe { time, transform, ease: Ease::Linear };
    let keys = [key(1.0, Transform::default()), key(3.0, end)];
    let mid = sample(&keys, 2.0).unwrap();
    assert!((mid.translation[0] - 1.0).abs() < 1e-6 && (mid.scale[1] - 2.0).abs() < 1e-6 && (mid.euler_deg()[1] - 45.0).abs() < 1e-3);
    assert_eq!(sample(&keys, 0.0), Some(Transform::default()));
    assert_eq!(sample(&keys, 9.0), Some(end));
    assert_eq!(sample(&[], 0.0), None);
}

#[test]
fn smooth_motion_passes_every_key_without_stopping_and_rests_at_the_ends() {
    let key = |time: f32, x: f32, ease| Keyframe { time, transform: Transform { translation: [x, 0.0, 0.0], ..Default::default() }, ease };
    let x = |k: &[Keyframe], t: f32| sample(k, t).unwrap().translation[0];
    let speed = |k: &[Keyframe], t: f32| (x(k, t + 1e-2) - x(k, t - 1e-2)) / 2e-2;
    use Ease::{Linear, Smooth};
    // 2 つのキーなら、よく使われる滑らかな出入りの式と同じ
    let two = [key(0.0, 0.0, Smooth), key(2.0, 4.0, Smooth)];
    for i in 0..=20 {
        let u = i as f32 / 20.0;
        assert!((x(&two, u * 2.0) - 4.0 * u * u * (3.0 - 2.0 * u)).abs() < 1e-5);
    }
    // 間のキーは止まらずに通る。止まっている区間は動かず、行き過ぎない
    let keys = [key(0.0, 0.0, Smooth), key(1.0, 2.0, Smooth), key(2.0, 4.0, Smooth), key(3.0, 4.0, Linear), key(4.0, 6.0, Linear)];
    for k in &keys {
        assert_eq!(x(&keys, k.time), k.transform.translation[0]);
    }
    assert!(speed(&keys, 1.0) > 1.9 && speed(&keys, 0.02).abs() < 0.3 && speed(&keys, 1.98).abs() < 0.3);
    let path: Vec<f32> = (0..=400).map(|i| x(&keys, i as f32 / 100.0)).collect();
    assert!(path.windows(2).all(|p| p[1] >= p[0] - 1e-5) && path[200..=300].iter().all(|v| (v - 4.0).abs() < 1e-5));

    // 回り込み: 10 度ごとのキーでも、中心までの距離と、中心を見る向きが保たれる。四元数の符号によらない
    let turn = |deg: f32| glam::Quat::from_rotation_y(deg.to_radians());
    let orbit: Vec<Keyframe> = (0..=36)
        .map(|i| {
            let r = turn(i as f32 * 10.0);
            let q = if i % 3 == 0 { -r } else { r };
            let t = Transform { translation: (r * Vec3::Z * 8.0).to_array(), rotation: q.to_array(), ..Default::default() };
            Keyframe { time: i as f32, transform: t, ease: Smooth }
        })
        .collect();
    for i in 100..3500 {
        let t = sample(&orbit, i as f32 / 100.0).unwrap();
        let at = Vec3::from(t.translation);
        assert!((at.length() - 8.0).abs() < 0.01, "{i}: {}", at.length());
        assert!((t.quat() * Vec3::Z).dot(at.normalize()) > 0.999_99, "{i}");
    }
}

#[test]
fn smooth_scale_stays_between_the_keys_on_every_axis() {
    // 1 つの軸の大きな変化が、別の軸の拡大率を 0 や負にしない
    let key = |time: f32, scale| Keyframe { time, transform: Transform { scale, ..Default::default() }, ease: Ease::Smooth };
    let keys = [key(0.0, [1.0, 1.0, 9.0]), key(1.0, [1.0, 10.0, 0.1]), key(2.0, [17.0, 10.0, 9.0]), key(2.1, [0.01, 1.0, 9.0])];
    for i in 0..=210 {
        let t = i as f32 / 100.0;
        let s = sample(&keys, t).unwrap().scale;
        let j = keys.partition_point(|k| k.time <= t).clamp(1, keys.len() - 1);
        let (a, b) = (keys[j - 1].transform.scale, keys[j].transform.scale);
        for k in 0..3 {
            assert!(s[k] >= a[k].min(b[k]) - 1e-4 && s[k] <= a[k].max(b[k]) + 1e-4, "{t} 秒の {k} 軸: {s:?}");
        }
    }
}

#[test]
fn raycast_hits_nearest_surface() {
    let m = model(Primitive::Box { size: [2.0; 3] });
    let w = Mat4::from_translation(Vec3::new(5.0, 0.0, 0.0));
    let d = pick::raycast(&m, w, Vec3::new(5.0, 0.0, 10.0), Vec3::NEG_Z).unwrap();
    assert!((d - 9.0).abs() < 1e-4);
    assert!(pick::raycast(&m, w, Vec3::new(0.0, 0.0, 10.0), Vec3::NEG_Z).is_none());
}

#[test]
fn materials_are_compared_by_look_not_by_rounding() {
    let m = |name: &str, r: f32| Material { name: name.into(), base_color: [r, 0.02, 0.02, 1.0], ..Default::default() };
    let same = measure::same_materials;
    // SolidCraft が 8 ビットの色に丸めた実際の値
    assert!(same(&[m("赤", 0.8), m("黒", 0.0)], &[m("黒", 0.0), m("赤", 0.7991)]));
    assert!(!same(&[m("赤", 0.8)], &[m("赤", 0.78)]));
    assert!(!same(&[m("赤", 0.8)], &[m("朱", 0.8)]));
    assert!(!same(&[m("赤", 0.8)], &[m("赤", 0.8), m("黒", 0.0)]));
}

#[test]
fn a_closed_shape_split_by_material_is_still_closed() {
    let cube = Primitive::Box { size: [2.0, 3.0, 4.0] }.build().unwrap();
    let face = |i: usize| {
        let v = i * 4..i * 4 + 4;
        let mesh = Mesh {
            positions: cube.positions[v.clone()].to_vec(),
            normals: cube.normals[v.clone()].to_vec(),
            uvs: cube.uvs[v].to_vec(),
            indices: vec![0, 1, 2, 0, 2, 3],
            ..Default::default()
        };
        Part {
            name: format!("{i}"),
            parent: None,
            object: None,
            mesh,
            material: Material { name: format!("{i}"), ..Default::default() },
            textures: Default::default(),
        }
    };
    let mut m = Model { parts: (0..6).map(face).collect(), warnings: vec![] };
    let r = measure(&m);
    assert_eq!((r.open_edges, r.parts), (0, 6));
    assert!((r.volume.unwrap() - 24.0).abs() < 1e-6);
    // 1 面を取れば開いた形になる
    m.parts.pop();
    assert_eq!((measure(&m).open_edges, measure(&m).volume), (4, None));
}

#[test]
fn doubled_or_inconsistent_open_surfaces_are_not_closed() {
    let cube = Primitive::Box { size: [1.0; 3] }.build().unwrap();
    // 上の面を抜いた箱を 2 枚重ねると、どの辺も偶数回通るが、閉じてはいない
    let mut open = cube.clone();
    open.indices.drain(24..30);
    let part = |mesh: &Mesh| Part {
        name: "p".into(),
        parent: None,
        object: None,
        mesh: mesh.clone(),
        material: Material::default(),
        textures: Default::default(),
    };
    let r = measure(&Model { parts: vec![part(&open), part(&open)], warnings: vec![] });
    assert_eq!((r.open_edges, r.volume), (4, None));
    // 1 面だけ裏返っていれば、体積は信用できない
    let mut flipped = cube.clone();
    flipped.indices.swap(0, 1);
    flipped.indices.swap(3, 4);
    assert_eq!(measure(&Model { parts: vec![part(&flipped)], warnings: vec![] }).volume, None);
    // 閉じた箱が 2 つ接していても、それぞれは閉じている
    let two = Model { parts: vec![part(&cube), part(&cube.transformed(Mat4::from_translation(Vec3::X)))], warnings: vec![] };
    assert!((measure(&two).volume.unwrap() - 2.0).abs() < 1e-6);
}
