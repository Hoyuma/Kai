//! 動画を、実物の GPU と Blender で確かめる (契約 §20)。
use crate::Client;
use crate::world::{Set, call, golden};
use kai_core::geom::Image;
use kai_core::{Kai, KaiError, blender, movie, tools};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

fn pixels(f: &Path) -> Image {
    Image::decode(&std::fs::read(f).unwrap(), u64::MAX).unwrap()
}
fn mean_difference(a: &Image, b: &Image) -> f64 {
    let sum: u64 = a.rgba.iter().zip(&b.rgba).map(|(x, y)| u64::from(x.abs_diff(*y))).sum();
    // 透明度は同じなので、色だけで割る
    sum as f64 / (a.rgba.len() / 4 * 3) as f64
}

// Integrity: INV-022
#[test]
#[ignore = "e2e: 実物の Blender が要る"]
fn e2e_movie_keeps_the_order_and_the_colours_of_every_frame() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("frames")).unwrap();
    let (n, w, h) = (24u32, 320u32, 180u32);
    // 左から黒・赤・緑・青・灰・肌・空・白。右下の四角は、コマごとに明るくなる
    let colours =
        [[0, 0, 0], [200, 30, 30], [30, 160, 40], [30, 50, 190], [128, 128, 128], [224, 172, 140], [120, 170, 220], [255, 255, 255]];
    let frames: Vec<Image> = (0..n)
        .map(|i| {
            let px = (0..h).flat_map(|y| (0..w).map(move |x| (x, y)));
            let px = px.flat_map(|(x, y)| {
                let [r, g, b] = if y >= 120 { [(10 + i * 10) as u8; 3] } else { colours[(x / 40) as usize] };
                [r, g, b, 255]
            });
            Image::new(w, h, px.collect())
        })
        .collect();
    for (i, f) in frames.iter().enumerate() {
        std::fs::write(d.path().join(format!("frames/frame-{i:05}.png")), f.encode().unwrap().1).unwrap();
    }
    let request = json!({"mode": "movie", "frames": "frames", "count": n, "fps": 24, "width": w, "height": h, "quality": "standard",
        "out": "movie.mp4", "check": (0..n).collect::<Vec<_>>()});
    let install = Kai::new(d.path().join("ws"), "cli").blender().unwrap();
    blender::run_worker(&install, d.path(), &request, Duration::from_secs(120), |_, _| {}, || false).unwrap();
    let t = movie::read_mp4(&std::fs::read(d.path().join("movie.mp4")).unwrap()).unwrap();
    assert_eq!((t.codec.as_str(), t.frames, t.size), ("avc1", n, [w, h]));
    assert!((t.seconds - 1.0).abs() < 1e-6, "{}", t.seconds);
    for i in 0..n as usize {
        let back = pixels(&d.path().join(format!("check-{i}.png")));
        let to = |j: usize| mean_difference(&back, &frames[j]);
        assert!(to(i) < 1.5, "{i} 枚目の色がずれた: {}", to(i));
        assert!((0..n as usize).all(|j| j == i || to(j) > to(i) + 1.0), "{i} 枚目の順番が違う");
    }
}

// Integrity: INV-019, INV-020, INV-022
#[test]
#[ignore = "e2e: GPU が要る"]
fn e2e_movie_frames_are_the_same_as_stills_and_do_not_flicker() {
    let s = Set::new();
    golden(&s);
    let v = call(&s.kai, "world_inspect", json!({"project": "p", "world_id": s.world}));
    let cam = &v["cameras"][0]["id"];
    // ゆっくり寄る。日陰の光の範囲 (視点の周り 2 m ごと) が、途中で切り替わる
    s.edit(json!([{"op": "move_camera", "camera_id": cam, "kind": "dolly", "amount": 3, "seconds": 2, "ease": "linear"}]));
    let kai = s.kai.clone().with_blender(Err(KaiError::new("disabled", "使わない")));
    let args = json!({"project": "p", "world_id": s.world, "camera_id": cam, "width": 640, "height": 360, "fps": 30, "wait_seconds": 50});
    let j = call(&kai, "world_movie", args);
    assert_eq!(j["status"], "succeeded", "{j}");
    let root = kai.open_project("p").unwrap().root().to_path_buf();
    let first = root.join(j["result"]["path"].as_str().unwrap());
    let frame = |i: u32| pixels(&first.with_file_name(format!("frame-{i:05}.png")));
    let all: Vec<Image> = (0..60).map(frame).collect();

    for i in [0u32, 7, 31, 59] {
        let still = tools::call(
            &kai,
            "world_capture",
            json!({"project": "p", "world_id": s.world, "camera_id": cam, "width": 640, "height": 360, "time": movie::time_of(0.0, 30, i)}),
        );
        let still = Image::decode(&still.unwrap().png.unwrap(), u64::MAX).unwrap();
        assert!(still.rgba == all[i as usize].rgba, "{i} 枚目が、静止画と違う");
    }

    // ちらつき: 絵が飛べば、その前後だけ「続くコマの差」が隣より大きくなる
    let steps: Vec<f64> = all.windows(2).map(|p| mean_difference(&p[0], &p[1])).collect();
    let jump = |i: usize| steps[i] - (steps[i - 1] + steps[i + 1]) / 2.0;
    let worst = (1..steps.len() - 1).map(|i| (jump(i), i)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    println!("続くコマの差: {}", steps.iter().map(|s| format!("{s:.2}")).collect::<Vec<_>>().join(" "));
    // 全体の明るさは、動きではほとんど変わらない
    let whole: Vec<f64> = all.iter().map(|f| f.rgba.iter().map(|v| f64::from(*v)).sum::<f64>() / f.rgba.len() as f64).collect();
    let bump = |i: usize| (whole[i] - (whole[i - 1] + whole[i + 1]) / 2.0).abs();
    let bright = (1..whole.len() - 1).map(|i| (bump(i), i)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    println!("差の飛び 最大 {worst:?}　明るさの飛び 最大 {bright:?}");
    assert!(worst.0 < 0.5 && bright.0 < 0.2, "絵が飛んでいる: {worst:?} {bright:?}");
}

// Integrity: INV-009, INV-022
#[test]
#[ignore = "e2e: 実物の Blender と GPU が要る"]
fn e2e_movie_is_made_from_start_to_end_over_mcp() {
    let d = tempfile::tempdir().unwrap();
    let mut c = Client::start(d.path());
    c.ok("project_create", json!({"project": "p"}));
    let red = json!({"project": "p", "name": "箱", "primitive": {"shape": "box", "size": [2, 2, 2]}, "material": {"base_color": [0.7, 0.05, 0.03, 1]}});
    let a = c.ok("mesh_create_primitive", red)["asset_id"].clone();
    let w = c.ok("world_create", json!({"project": "p", "name": "w"}))["world_id"].clone();
    let ops = json!([{"op": "place", "asset_id": a}, {"op": "set_camera", "name": "前", "location": [0, 2, 9], "look_at": [0, 0, 0]}]);
    let made = c.ok("world_edit", json!({"project": "p", "world_id": w, "base_generation": 1, "operations": ops}));
    let cam = made["ids"][1].clone();
    let ops = json!([{"op": "move_camera", "camera_id": cam, "kind": "dolly", "amount": 4, "seconds": 1}]);
    c.ok("world_edit", json!({"project": "p", "world_id": w, "base_generation": 2, "operations": ops}));
    let ask = json!({"project": "p", "world_id": w, "width": 320, "height": 180, "fps": 24, "request_id": "1", "wait_seconds": 50});
    let j = c.ok("world_movie", ask.clone());
    assert_eq!(j["status"], "succeeded", "{j}");
    let r: movie::Movie = serde_json::from_value(j["result"].clone()).unwrap();
    assert_eq!((r.format.as_str(), r.frames, r.seconds, r.generation), ("mp4", 24, 1.0, 3));
    let check = r.conversion.unwrap();
    assert!(check.mean < 1.5 && check.bias.iter().all(|b| b.abs() < 1.0), "{check:?}");
    let again: Value = c.ok("world_movie", ask);
    assert_eq!(again["id"], j["id"]);
    let file = std::fs::read(d.path().join("p").join(&r.path)).unwrap();
    assert_eq!(movie::read_mp4(&file).unwrap().frames, 24);
    c.close();
}
