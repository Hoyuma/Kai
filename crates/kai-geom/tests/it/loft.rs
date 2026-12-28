use kai_geom::loft::{Axis, Crease, Loft, Repeat, SectionCrease};
use kai_geom::*;
use serde_json::{Value, json};
use std::f32::consts::TAU;

fn loft(v: Value) -> Loft {
    serde_json::from_value(v).unwrap()
}
fn seen(l: &Loft) -> Measurement {
    let mesh = l.build().unwrap();
    let part = Part { name: "p".into(), parent: None, object: None, mesh, material: Material::default(), textures: Default::default() };
    measure(&Model { parts: vec![part], warnings: vec![] })
}
/// 半径 r の輪。回る向きは `turn` の符号で選ぶ。
fn ring(z: f32, r: f32, n: usize, turn: f32) -> Vec<[f32; 3]> {
    (0..n).map(|i| (i as f32 / n as f32 * TAU * turn).sin_cos()).map(|(s, c)| [r * c, r * s, z]).collect()
}
fn bare(sections: Vec<Vec<[f32; 3]>>) -> Loft {
    let mut l = loft(json!({"sections": []}));
    l.sections = sections;
    l
}
fn square(z: f32, s: f32) -> Vec<[f32; 3]> {
    vec![[-s, -s, z], [s, -s, z], [s, s, z], [-s, s, z]]
}
fn sharp(n: usize) -> Vec<Crease> {
    (0..n).map(|point| Crease { point, strength: 1.0, first: None, last: None }).collect()
}

// Integrity: INV-005
#[test]
fn a_loft_passes_through_every_point_and_matches_theory() {
    for turn in [1.0, -1.0] {
        // 円柱: 点の回る向きが逆でも、面は外を向き、体積は正になる
        let mut l = bare(vec![ring(-1.0, 0.5, 16, turn), ring(0.2, 0.5, 16, turn), ring(1.0, 0.5, 16, turn)]);
        l.steps = [2, 16];
        let mesh = l.build().unwrap();
        for p in l.sections.iter().flatten() {
            assert!(mesh.positions.contains(p), "{p:?}");
        }
        let m = seen(&l);
        assert!((m.volume.unwrap() / (std::f64::consts::PI * 0.25 * 2.0) - 1.0).abs() < 2e-3, "{:?}", m.volume);
        assert!((m.size[0] - 1.0).abs() < 1e-6 && (m.size[2] - 2.0).abs() < 1e-6);
        assert!(validate(&m).iter().all(|c| c.status == CheckStatus::Pass) && m.open_edges == 0);
    }
    // すべての点を折れば、平らな面の箱になる
    let mut b = bare(vec![square(0.0, 1.0), square(1.0, 1.0), square(3.0, 1.0)]);
    b.creases = sharp(4);
    let m = seen(&b);
    assert!((m.volume.unwrap() - 12.0).abs() < 1e-6 && (m.area - 32.0).abs() < 1e-6, "{m:?}");
}

#[test]
fn creases_can_run_along_part_of_the_length_or_across_it() {
    let sections: Vec<_> = (0..5).map(|i| square(i as f32, 1.0)).collect();
    let corner = |l: &Loft, z: f32| {
        // 断面 z で、角 (1, 1) の隣の点までの間がどれだけ膨らむか
        l.build().unwrap().positions.iter().filter(|p| p[2] == z).map(|p| p[0]).fold(0.0, f32::max)
    };
    let mut l = bare(sections);
    l.creases = (0..4).map(|point| Crease { point, strength: 1.0, first: Some(3), last: None }).collect();
    assert!(corner(&l, 0.0) > 1.1 && (corner(&l, 4.0) - 1.0).abs() < 1e-6);
    // 断面に沿う折れ目: 山形の頂点の前後が直線になる
    let mut roof = bare(vec![square(0.0, 1.0), square(1.0, 2.0), square(2.0, 1.0)]);
    roof.creases = sharp(4);
    let round = seen(&roof).volume.unwrap();
    roof.section_creases = vec![SectionCrease { section: 1, strength: 1.0 }];
    let v = seen(&roof).volume.unwrap();
    // 角錐台 2 つ
    assert!((v - 2.0 * (4.0 + 16.0 + 8.0) / 3.0).abs() < 1e-5 && round > v + 0.1, "{v} {round}");
}

#[test]
fn mirrored_pointed_closed_and_repeated_shapes_are_solid() {
    let half = |x: f32, s: f32| vec![[x, s, 0.0], [x, s * 0.7, s * 0.8], [x, -s * 0.6, s], [x, -s, 0.0]];
    let mut car = bare(vec![vec![[-1.0, 0.0, 0.0]; 4], half(-0.6, 0.4), half(0.5, 0.5), half(1.0, 0.2)]);
    car.mirror = Some(Axis::Z);
    let m = seen(&car);
    assert!(m.open_edges == 0 && m.volume.unwrap() > 0.5);
    let b = m.bounds.unwrap();
    assert!((b.min[2] + b.max[2]).abs() < 1e-6 && b.min[0] == -1.0 && b.max[0] == 1.0, "{b:?}");

    // 輪: 半径 1 と 0.2 のトーラス
    let tube = |a: f32| {
        (0..12)
            .map(|i| (i as f32 / 12.0 * TAU).sin_cos())
            .map(|(s, c)| [(1.0 + 0.2 * c) * a.cos(), 0.2 * s, (1.0 + 0.2 * c) * a.sin()])
            .collect()
    };
    let mut torus = bare((0..16).map(|i| tube(i as f32 / 16.0 * TAU)).collect());
    torus.closed = true;
    let v = seen(&torus).volume.unwrap();
    assert!((v / (2.0 * std::f64::consts::PI.powi(2) * 0.04) - 1.0).abs() < 1e-2, "{v}");

    let mut spoke = bare(vec![
        ring(0.0, 0.1, 8, 1.0).iter().map(|p| [p[0], 1.0, p[1]]).collect(),
        ring(0.0, 0.05, 8, 1.0).iter().map(|p| [p[0], 2.0, p[1]]).collect(),
    ]);
    let one = seen(&spoke).volume.unwrap();
    spoke.repeat = Some(Repeat { axis: Axis::Z, count: 4 });
    let all = seen(&spoke);
    assert!((all.volume.unwrap() / one - 4.0).abs() < 1e-4 && (all.size[0] - 4.0).abs() < 1e-6, "{all:?}");
}

#[test]
fn a_curved_band_and_a_flat_top_are_capped_without_slivers() {
    // C 形の帯。中心から放射状には張れない
    let arc = |r: f32, back: bool| {
        (0..13)
            .map(move |i| if back { 12 - i } else { i })
            .map(move |i| (i as f32 / 12.0 * 4.0).sin_cos())
            .map(move |(s, c)| (r * c, r * s))
    };
    let band = |z: f32| arc(1.0, false).chain(arc(0.9, true)).map(|(x, y)| [x, y, z]).collect::<Vec<_>>();
    let mut l = bare(vec![band(0.0), band(0.3)]);
    l.creases = [0, 12, 13, 25].map(|point| Crease { point, strength: 1.0, first: None, last: None }).to_vec();
    let m = seen(&l);
    assert!((m.volume.unwrap() / (0.5 * 4.0 * (1.0 - 0.81) * 0.3) - 1.0).abs() < 5e-3 && m.degenerate_triangles == 0, "{m:?}");
    // 一直線に並んだ点
    let flat = |z: f32| vec![[-1.0, 0.0, z], [0.0, 0.0, z], [1.0, 0.0, z], [1.0, 1.0, z], [0.0, 1.0, z], [-1.0, 1.0, z]];
    let mut l = bare(vec![flat(0.0), flat(1.0)]);
    l.creases = sharp(6);
    assert_eq!(seen(&l).degenerate_triangles, 0);
}

/// 始める前に数えた三角形が、できた数と合う。多く数えると、作れる形まで断ってしまう。
#[test]
fn triangles_are_counted_exactly_before_building() {
    let half = |x: f32, on: f32| vec![[x, 1.0, on], [x, 0.5, 1.0], [x, -0.5, 1.0], [x, -1.0, on]];
    let mut open = bare(vec![ring(1.0, 0.2, 128, 1.0), ring(2.0, 0.2, 128, 1.0)]);
    open.steps = [16, 16];
    open.repeat = Some(Repeat { axis: Axis::X, count: 2 });
    let mut torus = bare(
        (0..5)
            .map(|i| i as f32 / 5.0 * TAU)
            .map(|a| ring(0.0, 0.2, 8, 1.0).iter().map(|p| [(1.0 + p[0]) * a.cos(), p[1], (1.0 + p[0]) * a.sin()]).collect())
            .collect(),
    );
    torus.closed = true;
    let mirrored = |on: f32| Loft { mirror: Some(Axis::Z), ..bare(vec![half(0.0, on), half(1.0, on)]) };
    let mut tip = bare(vec![vec![[0.0; 3]; 8], ring(1.0, 0.5, 8, 1.0)]);
    tip.steps = [1, 1];
    let mut both = bare(vec![vec![[0.0; 3]; 8], ring(1.0, 0.5, 8, 1.0), vec![[0.0, 0.0, 2.0]; 8]]);
    both.steps = [3, 2];
    for (i, l) in [open, torus, mirrored(0.0), mirrored(0.2), tip, both].iter().enumerate() {
        let made = l.build().unwrap().indices.len() / 3;
        assert_eq!(l.triangle_limit(), made, "{i}");
    }
}

// Integrity: INV-008
#[test]
fn shapes_that_cannot_be_solid_are_refused_with_a_reason() {
    let ok = vec![square(0.0, 1.0), square(1.0, 1.0), square(2.0, 1.0)];
    let with = |f: &dyn Fn(&mut Loft)| {
        let mut l = bare(ok.clone());
        f(&mut l);
        l.build().err().map(|e| e.message).unwrap_or_default()
    };
    assert_eq!(with(&|_| {}), "");
    type Change<'a> = (&'a str, &'a dyn Fn(&mut Loft));
    let cases: [Change; 14] = [
        ("断面は 2〜128", &|l| l.sections.truncate(1)),
        ("点の数が", &|l| l.sections[1].truncate(3)),
        ("範囲の数で", &|l| l.sections[1][0][0] = f32::NAN),
        ("steps は", &|l| l.steps = [0, 4]),
        ("count は", &|l| l.repeat = Some(Repeat { axis: Axis::X, count: 1 })),
        ("creases の", &|l| l.creases = vec![Crease { point: 9, strength: 1.0, first: None, last: None }]),
        ("creases の", &|l| l.creases = vec![Crease { point: 0, strength: 1.5, first: None, last: None }]),
        ("両端の断面だけ", &|l| l.sections[1] = vec![[0.0; 3]; 4]),
        ("片側だけに", &|l| l.mirror = Some(Axis::X)),
        ("ほとんど同じ位置", &|l| l.sections[0][1] = l.sections[0][0]),
        // 8 の字の断面
        ("点の並び", &|l| l.sections.iter_mut().for_each(|s| s.swap(1, 2))),
        // 戻ってくる断面
        ("交わっています", &|l| {
            l.sections[2].iter_mut().for_each(|p| *p = [p[0] * 0.5, p[1] * 0.5 + 0.8, 0.5]);
        }),
        // 厚みの無い形
        ("", &|l| l.sections.iter_mut().flatten().for_each(|p| p[1] = 0.0)),
        ("三角形は", &|l| {
            l.sections = (0..128).map(|i| ring(i as f32, 1.0, 128, 1.0)).collect();
            l.steps = [16, 16];
        }),
    ];
    for (i, (want, change)) in cases.iter().enumerate() {
        let got = with(change);
        assert!(!got.is_empty() && got.contains(want), "{i}: {got}");
    }
    // 点の無い断面・1 点だけの断面は、折り返す前に断る
    for section in [json!([]), json!([[0, 1, 0]])] {
        for mirror in [json!("x"), Value::Null] {
            let e = loft(json!({"sections": [section, section], "mirror": mirror})).build().unwrap_err();
            assert!(e.code == "invalid_argument" && e.message.contains("2 個以上"), "{section} {mirror}: {e}");
        }
    }
    // 上限を 1 割だけ超える形も断る
    let mut l = bare((0..110).map(|i| ring(i as f32, 1.0, 100, 1.0)).collect());
    l.steps = [10, 1];
    assert!(l.triangle_limit() > kai_geom::loft::MAX_TRIANGLES);
    assert_eq!(l.build().err().map(|e| e.code), Some("limit_exceeded"));
    // 繰り返した後の合計で数える。1 つ分なら作れる
    let mut l = bare((0..11).map(|i| ring(i as f32 * 0.1, 1.0, 100, 1.0).iter().map(|p| [p[0], p[1] + 5.0, p[2]]).collect()).collect());
    l.steps = [10, 1];
    assert!(l.build().is_ok());
    l.repeat = Some(Repeat { axis: Axis::Z, count: 10 });
    assert_eq!(l.build().err().map(|e| e.code), Some("limit_exceeded"));
    // 同じ平面で重なる面: 両端のふたが同じ場所にある形と、ずれて重なる形
    for last in [1.0, 0.7] {
        let mut l = bare([(0.0, 1.0), (1.0, 2.0), (1.0, 1.5), (0.0, last)].map(|(z, r)| square(z, r)).to_vec());
        l.creases = sharp(4);
        l.steps = [1, 1];
        let e = l.build().unwrap_err();
        assert!(e.code == "invalid_argument" && e.message.contains("交わっています"), "{last}: {e}");
    }
    // 折り返す面から外れた 1 点には、左右対称に閉じられない
    let tip =
        |x: f32| loft(json!({"sections": [vec![[x, -1.0, 0.0]; 3], [[0, 0, 1], [1, 0, 0], [0, 0, -1]]], "mirror": "x", "steps": [1, 1]}));
    let e = tip(0.5).build().unwrap_err();
    assert!(e.code == "invalid_argument" && e.message.contains("折り返す面の上"), "{e}");
    assert!(tip(0.0).build().is_ok());
    // 知らない項目は受け取らない
    assert!(serde_json::from_value::<Loft>(json!({"sections": [], "formula": "sin(x)"})).is_err());
}
