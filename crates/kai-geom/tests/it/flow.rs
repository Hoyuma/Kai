use kai_geom::flow::{Domain, Front, NEAR, WHEEL, Wheel, domain, is_solid};
use kai_geom::*;

fn part(name: &str, p: Primitive, at: [f32; 3], turn: [f32; 3]) -> Part {
    let mut t = Transform { translation: at, ..Default::default() };
    t.set_euler_deg(turn);
    Part {
        name: name.into(),
        parent: None,
        object: None,
        mesh: p.build().unwrap().transformed(t.matrix()),
        material: Material::default(),
        textures: Default::default(),
    }
}
fn cube(name: &str, size: [f32; 3], at: [f32; 3]) -> Part {
    part(name, Primitive::Box { size }, at, [0.0; 3])
}
fn model(parts: Vec<Part>) -> Model {
    Model { parts, warnings: vec![] }
}
fn solid(d: &Domain) -> usize {
    d.cells.iter().filter(|c| is_solid(**c)).count()
}
fn wheel(n: &str) -> Wheel {
    Wheel { parts: vec![n.into()] }
}

// Integrity: INV-005
#[test]
fn a_shape_keeps_its_volume_and_front_area_on_the_grid() {
    // 重なった 2 つの箱: 2×1×1 と、中に半分入った 1×1×1
    let m = model(vec![cube("a", [2.0, 1.0, 1.0], [5.0, 3.5, 7.0]), cube("b", [1.0, 1.0, 1.0], [5.0, 4.0, 7.0])]);
    for front in [Front::PlusX, Front::MinusX] {
        let d = domain(&m, front, true, 40, &[]).unwrap();
        assert!(d.half && d.repaired == 0.0, "{}", d.repaired);
        let volume = solid(&d) as f32 * d.dx.powi(3) * 2.0;
        assert!((volume - 2.5).abs() < 0.13, "{volume}");
        assert!((d.frontal_area - 1.5).abs() < 0.08, "{}", d.frontal_area);
    }
    // 横を前にすれば、幅 2 m の面が風を受ける
    let d = domain(&m, Front::PlusZ, true, 20, &[]).unwrap();
    assert!((d.frontal_area - 2.5).abs() < 0.15, "{}", d.frontal_area);
    assert!((d.length - 1.0).abs() < 1e-5);
}

#[test]
fn no_wall_rises_above_a_dense_mesh_and_hidden_pockets_are_filled() {
    let m = model(vec![part("s", Primitive::Sphere { radius: 1.0, segments: 128 }, [0.0, 1.0, 0.0], [0.0; 3])]);
    let d = domain(&m, Front::PlusX, false, 40, &[]).unwrap();
    let top = d.n[1] - 1;
    assert!((0..d.n[2]).all(|z| (0..d.n[0]).all(|x| !is_solid(d.cells[d.id(x, top, z)]))));
    let volume = solid(&d) as f32 * d.dx.powi(3) * 2.0;
    assert!((volume / 4.18879 - 1.0).abs() < 0.02, "{volume}");
    // 上の面が 1 枚欠けていて、出入りの数が合わない列がある。それでも天井まで壁を立てない
    let mut torn = part("s", Primitive::Sphere { radius: 1.0, segments: 32 }, [0.0, 1.0, 0.0], [0.0; 3]);
    torn.mesh.indices.drain(3 * 200..3 * 201);
    let d = domain(&model(vec![torn]), Front::PlusX, false, 40, &[]).unwrap();
    assert!(d.repaired > 0.0 && d.repaired < 0.05, "{}", d.repaired);
    assert!((0..d.n[2]).all(|z| (0..d.n[0]).all(|x| !is_solid(d.cells[d.id(x, d.n[1] - 1, z)]))));
    // 6 枚の板で囲った空洞は、外の空気とつながらない
    let t = 0.2;
    let mut walls = Vec::new();
    for s in [-0.9f32, 0.9] {
        walls.push(cube("x", [t, 2.0, 2.0], [s, 0.0, 0.0]));
        walls.push(cube("y", [2.0, t, 2.0], [0.0, s, 0.0]));
        walls.push(cube("z", [2.0, 2.0, t], [0.0, 0.0, s]));
    }
    let d = domain(&model(walls), Front::PlusX, false, 40, &[]).unwrap();
    assert!((solid(&d) as f32 * d.dx.powi(3) * 2.0 - 8.0).abs() < 0.4);
}

#[test]
fn surfaces_point_outward_even_close_to_the_road_and_edges_do_not_slip() {
    // 床から 4 格子だけ浮いた箱 (脚で支える)
    let m = model(vec![cube("a", [4.0, 1.0, 2.0], [0.0, 0.9, 0.0]), cube("leg", [0.2, 0.5, 0.2], [0.0, 0.25, 0.0])]);
    let d = domain(&m, Front::PlusX, true, 40, &[]).unwrap();
    assert_eq!(d.gap, Some(4.0));
    let probe = |x: f32, y: f32, z: f32| {
        let f = |v: f32, k: usize| ((v - d.origin[k]) / d.dx) as usize;
        let c = d.cells[d.id(f(x, 0), f(y, 1), f(z, 2))];
        assert!(c >= NEAR, "{x} {y} {z}");
        d.normals[(c - NEAR) as usize]
    };
    // 床下の面は下を向く。床の写しと打ち消し合って横を向かない
    let under = probe(1.0, 0.35, 0.45);
    assert!(under[1] < -0.99 && under[3] > 0.99, "{under:?}");
    let roof = probe(0.0, 1.45, 0.45);
    assert!(roof[1] > 0.99 && roof[3] > 0.99, "{roof:?}");
    let edge = probe(1.95, 1.45, 0.45);
    assert!(edge[3] < 0.05, "{edge:?}");
}

#[test]
fn wheels_are_found_by_name_and_their_axle_from_their_shape() {
    let tyre =
        |n: &str, x: f32, z: f32| part(n, Primitive::Cylinder { radius: 0.4, height: 0.3, segments: 64 }, [x, 0.4, z], [90.0, 0.0, 0.0]);
    let mut parts = vec![cube("車体", [4.0, 0.8, 1.4], [0.0, 0.9, 0.0])];
    for (n, x) in [("前輪", 1.2), ("後輪", -1.2)] {
        parts.push(tyre(&format!("{n}左"), x, 0.9));
        parts.push(tyre(&format!("{n}右"), x, -0.9));
    }
    let m = model(parts);
    let d = domain(&m, Front::PlusX, true, 80, &[wheel("前輪"), wheel("後輪")]).unwrap();
    for (w, x) in d.wheels.iter().zip([1.2, -1.2]) {
        assert!((w[0] - x).abs() < 1e-4 && (w[1] - 0.4).abs() < 1e-3 && (w[3] - 0.4).abs() < 1e-3, "{w:?}");
    }
    for k in 0..2 {
        assert!(d.cells.iter().filter(|c| **c == WHEEL + k).count() > 500);
    }
    assert_eq!(d.slices.len(), 2);
    for (w, why) in [
        (vec![wheel("無い")], "当てはまる部品がありません"),
        (vec![Wheel { parts: vec!["前輪".into(), "後輪".into()] }], "円になっていません"),
        (vec![wheel("前輪"), wheel("前")], "2 つ以上"),
        (vec![wheel("")], "名前の始まり"),
    ] {
        let e = domain(&m, Front::PlusX, true, 40, &w).unwrap_err();
        assert!(e.code == "invalid_argument" && e.message.contains(why), "{e}");
    }
}

#[test]
fn lopsided_shapes_are_solved_whole_and_impossible_requests_are_refused() {
    let m = model(vec![cube("a", [2.0, 1.0, 1.0], [0.0, 0.5, 0.0]), cube("b", [0.5, 0.5, 0.5], [0.0, 1.25, 0.2])]);
    let d = domain(&m, Front::PlusX, true, 40, &[]).unwrap();
    assert!(!d.half && d.origin[2] < -1.0);
    let code = |m: &Model, cells| domain(m, Front::PlusX, true, cells, &[]).unwrap_err().code;
    assert_eq!(code(&m, 8), "invalid_argument");
    assert_eq!(code(&model(vec![]), 40), "invalid_argument");
    assert_eq!(code(&model(vec![part("p", Primitive::Plane { size: [1.0, 1.0] }, [0.0; 3], [0.0; 3])]), 40), "invalid_argument");
    // 薄く長い塔は、前後に比べて縦横の格子が多すぎる
    assert_eq!(code(&model(vec![cube("t", [0.1, 5.0, 5.0], [0.0; 3])]), 200), "limit_exceeded");
}

#[test]
fn measuring_planes_stay_clear_of_the_shape_even_on_a_coarse_grid() {
    let long = model(vec![cube("a", [4.0, 1.0, 1.0], [0.0, 0.5, 0.0])]);
    let short = model(vec![cube("a", [1.0, 1.0, 1.0], [0.0; 3])]);
    for (m, ground) in [(&long, true), (&short, false)] {
        for cells in [16, 24, 40] {
            let d = domain(m, Front::PlusX, ground, cells, &[]).unwrap();
            let filled = |x: usize| d.cells.iter().skip(x).step_by(d.n[0]).any(|c| is_solid(*c));
            let body: Vec<usize> = (0..d.n[0]).filter(|x| filled(*x)).collect();
            let [rear, fore] = d.planes;
            assert!(
                d.sponge < rear && rear + 4 <= body[0] && body[body.len() - 1] + 4 <= fore && fore + 2 < d.n[0],
                "{cells}: {:?}",
                d.planes
            );
        }
    }
}

#[test]
fn a_wheel_turning_on_one_side_only_is_solved_whole() {
    let tyre = |n: &str, z: f32| part(n, Primitive::Cylinder { radius: 0.4, height: 0.3, segments: 64 }, [1.0, 0.4, z], [90.0, 0.0, 0.0]);
    let m = model(vec![cube("車体", [4.0, 0.8, 1.4], [0.0, 0.9, 0.0]), tyre("左", 0.9), tyre("右", -0.9)]);
    let half = |w: &[Wheel]| domain(&m, Front::PlusX, true, 40, w).unwrap().half;
    assert!(half(&[]) && half(&[Wheel { parts: vec!["左".into(), "右".into()] }]));
    // 左右を別の組にしても、同じ軸なら同じ動き
    assert!(half(&[wheel("左"), wheel("右")]));
    for one in ["左", "右"] {
        let d = domain(&m, Front::PlusX, true, 40, &[wheel(one)]).unwrap();
        assert!(!d.half, "{one}");
        let turning = |side: f32| {
            (0..d.n[2])
                .filter(|z| d.at(0, 0, *z).z * side > 0.0)
                .any(|z| d.cells[z * d.n[0] * d.n[1]..(z + 1) * d.n[0] * d.n[1]].contains(&WHEEL))
        };
        assert_eq!((turning(1.0), turning(-1.0)), (one == "左", one == "右"));
    }
}
