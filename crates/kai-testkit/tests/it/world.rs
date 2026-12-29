//! 世界の保存・版の固定・まとめての編集・接地。
use crate::bench;
use kai_core::Store;
use kai_core::service::JobOptions;
use kai_core::tools;
use kai_core::world::WorldRenderParams;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

fn call(k: &kai_core::Kai, name: &str, v: Value) -> kai_core::Result<Value> {
    tools::call(k, name, v).map(|o| o.value)
}
fn cube(k: &kai_core::Kai, name: &str) -> Value {
    call(k, "mesh_create_primitive", json!({"project": "試作", "name": name, "primitive": {"shape": "box", "size": [2, 1, 4]}})).unwrap()
}
fn terrain() -> Value {
    json!({"op": "set_terrain", "terrain": {"seed": 3, "size_m": 600, "cells": 32, "relief": {"kind": "mountains", "height_m": 120, "feature_m": 200, "valley_m": 20, "rolling_m": 3}, "surface": {"snow": 0.5}}})
}
fn edit(k: &kai_core::Kai, w: &str, g: u64, ops: Value) -> kai_core::Result<Value> {
    call(k, "world_edit", json!({"project": "試作", "world_id": w, "base_generation": g, "operations": ops}))
}
fn look(k: &kai_core::Kai, w: &str) -> Value {
    call(k, "world_inspect", json!({"project": "試作", "world_id": w})).unwrap()
}
fn new_world(k: &kai_core::Kai) -> String {
    call(k, "world_create", json!({"project": "試作", "name": "峠"})).unwrap()["world_id"].as_str().unwrap().into()
}

// Integrity: INV-002, INV-013
#[test]
fn a_world_comes_back_after_restart_with_everything_and_pinned_revisions() {
    let b = bench();
    let car = cube(&b.kai, "車");
    let w = new_world(&b.kai);
    let ops = json!([
        terrain(),
        {"op": "set_road", "name": "道", "road": {"points": [[0, -250], [10, 0], [0, 250]]}},
        {"op": "place", "asset_id": car["asset_id"], "location": [3, 0, 5], "rotation_deg": [0, 30, 0], "snap": "align"},
        {"op": "set_scatter", "name": "石", "asset_id": car["asset_id"], "rules": {"seed": 2, "size": [200, 200], "spacing_m": 15}},
        {"op": "set_light", "light": {"name": "街灯", "kind": "spot", "location": [0, 5, 0], "power_w": 500}},
        {"op": "set_camera", "name": "前", "location": [0, 2, 12], "look_at": [3, 1, 5], "focal_length_mm": 50, "exposure_ev": 2.5},
        {"op": "set_environment", "environment": {"sun_elevation_deg": 12, "haze": {"visibility_km": 8}}},
    ]);
    let done = edit(&b.kai, &w, 1, ops).unwrap();
    let node = done["ids"][2].as_str().unwrap().to_string();
    edit(
        &b.kai,
        &w,
        2,
        json!([{"op": "update", "node_id": node, "materials": [{"name": "標準", "base_color": [0.5, 0, 0, 1], "clearcoat": 1}]}]),
    )
    .unwrap();
    let before = look(&b.kai, &w);
    assert!(before["scatters"][0]["placed"].as_u64().unwrap() > 20, "{before}");
    assert!(before["nodes"][0]["ground_gap_m"].as_f64().unwrap().abs() < 0.2);

    // 造形で新しい版を作っても、世界は変わらない
    let rev = call(&b.kai, "mesh_revise_primitive", json!({"project": "試作", "asset_id": car["asset_id"], "base_generation": b.store.load().unwrap().project.generation, "primitive": {"shape": "box", "size": [3, 3, 3]}})).unwrap();
    let again = kai_core::Kai::new(b.kai.workspace.clone(), "cli");
    let mut after = look(&again, &w);
    assert_eq!(after["nodes"][0]["revision_id"], car["revision_id"]);
    assert_eq!(after["nodes"][0]["newer_revision_id"], rev["revision_id"], "新しい版があることは伝える");
    assert_eq!(after["scatters"][0]["revision_id"], car["revision_id"]);
    after["nodes"][0]["newer_revision_id"] = Value::Null;
    after["scatters"][0]["newer_revision_id"] = Value::Null;
    assert_eq!(after, before);

    // 明示したときだけ替わる。別のモデルの版は断る
    let other = cube(&b.kai, "別");
    let swap = |r: &Value| edit(&b.kai, &w, 3, json!([{"op": "update", "node_id": node, "revision_id": r}]));
    assert_eq!(swap(&other["revision_id"]).unwrap_err().code, "invalid_argument");
    swap(&rev["revision_id"]).unwrap();
    assert_eq!(look(&b.kai, &w)["nodes"][0]["revision_id"], rev["revision_id"]);
    // 散布を直しても、書かなければ版は動かない
    let id = &before["scatters"][0]["id"];
    edit(&b.kai, &w, 4, json!([{"op": "set_scatter", "id": id, "name": "石", "asset_id": car["asset_id"], "rules": {"seed": 9, "size": [100, 100], "spacing_m": 15}}])).unwrap();
    assert_eq!(look(&b.kai, &w)["scatters"][0]["revision_id"], car["revision_id"]);
}

// Integrity: INV-002
#[test]
fn a_batch_applies_entirely_or_not_at_all() {
    let b = bench();
    let car = cube(&b.kai, "車");
    let w = new_world(&b.kai);
    let before = look(&b.kai, &w);
    let good = json!({"op": "place", "asset_id": car["asset_id"]});
    for (bad, code) in [
        (json!({"op": "remove", "id": "nod_x"}), "not_found"),
        (json!({"op": "place", "asset_id": car["asset_id"], "location": [1e9, 0, 0]}), "invalid_argument"),
        (json!({"op": "place", "asset_id": car["asset_id"], "parent": "nod_none"}), "not_found"),
        (
            json!({"op": "set_scatter", "name": "x", "asset_id": car["asset_id"], "rules": {"size": [10, 10], "spacing_m": 1, "along_road": {"road": 3, "offset_m": 1, "side": "left"}}}),
            "not_found",
        ),
        (
            json!({"op": "set_scatter", "name": "x", "asset_id": car["asset_id"], "rules": {"size": [20000, 20000], "spacing_m": 0.05}}),
            "limit_exceeded",
        ),
        (json!({"op": "set_terrain", "terrain": {"generator": 99, "size_m": 100, "relief": {"kind": "flat"}}}), "unsupported"),
        (
            json!({"op": "set_terrain", "terrain": {"size_m": 100, "relief": {"kind": "height_map", "resource": "../x.png", "low_m": 0, "high_m": 1}}}),
            "invalid_argument",
        ),
        (json!({"op": "set_environment", "environment": {"hdri": {"resource": "none.hdr", "mode": "lighting"}}}), "invalid_argument"),
        (json!({"op": "set_environment", "environment": {"sun": 3}}), "invalid_argument"),
        (json!({"op": "set_camera", "name": "c", "location": [0, 0, 0], "look_at": [0, 0, 0]}), "invalid_argument"),
    ] {
        let e = edit(&b.kai, &w, 1, json!([good, bad])).unwrap_err();
        assert_eq!(e.code, code, "{bad} {e}");
        assert_eq!(look(&b.kai, &w), before, "{bad}");
    }
    // 親の循環
    let done = edit(&b.kai, &w, 1, json!([{"op": "group", "name": "a"}, {"op": "group", "name": "b"}])).unwrap();
    let (p, q) = (&done["ids"][0], &done["ids"][1]);
    let e =
        edit(&b.kai, &w, 2, json!([{"op": "update", "node_id": p, "parent": q}, {"op": "update", "node_id": q, "parent": p}])).unwrap_err();
    assert_eq!(e.code, "invalid_argument");
}

// Integrity: INV-001, INV-002
#[test]
fn a_failure_while_saving_a_world_keeps_the_world_and_the_models() {
    for point in ["commit.state", "commit.head"] {
        let b = bench();
        let car = cube(&b.kai, "車");
        let w = new_world(&b.kai);
        edit(&b.kai, &w, 1, json!([{"op": "place", "asset_id": car["asset_id"]}])).unwrap();
        let (before, models) = (look(&b.kai, &w), b.store.load().unwrap().state);
        let broken =
            b.store.clone().with_fault(Arc::new(move |p| if p == point { Err(std::io::Error::other("注入した障害")) } else { Ok(()) }));
        let ops: Vec<kai_core::world::WorldOp> = serde_json::from_value(json!([{"op": "rename", "name": "別の名前"}])).unwrap();
        assert!(b.kai.edit_world(&broken, &Default::default(), &w, &ops).is_err(), "{point}");
        assert_eq!(look(&b.kai, &w), before, "{point}");
        assert_eq!(b.store.load().unwrap().state, models);
        b.kai.edit_world(&b.store, &Default::default(), &w, &ops).unwrap();
        assert_eq!(look(&b.kai, &w)["name"], "別の名前");
    }
}

// Integrity: INV-002
#[test]
fn a_damaged_world_opens_from_the_version_before_it() {
    let b = bench();
    let w = new_world(&b.kai);
    edit(&b.kai, &w, 1, json!([{"op": "rename", "name": "二"}])).unwrap();
    let dir = b.store.root().join("worlds").join(&w);
    let last = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).max().unwrap();
    std::fs::write(&last, b"{}").unwrap();
    let v = look(&b.kai, &w);
    assert_eq!(v["name"], "峠");
    assert_eq!(v["warnings"].as_array().unwrap().len(), 1);
    // そのまま編集を続けられ、壊れた版は上書きしない
    edit(&b.kai, &w, 2, json!([{"op": "rename", "name": "三"}])).unwrap();
    let v = look(&b.kai, &w);
    assert_eq!((v["name"].as_str(), v["warnings"].as_array().unwrap().len()), (Some("三"), 0));
    assert_eq!(std::fs::read(&last).unwrap(), b"{}");
    let g = v["generation"].as_u64().unwrap();
    call(&b.kai, "world_undo", json!({"project": "試作", "world_id": w, "base_generation": g})).unwrap();
    assert_eq!(look(&b.kai, &w)["name"], "峠");
}

// Integrity: INV-003, INV-004
#[test]
fn stale_and_resent_world_edits_do_not_apply_twice() {
    let b = bench();
    let (w, other) = (new_world(&b.kai), new_world(&b.kai));
    let send = |id: &str, name: &str, g: u64| {
        call(
            &b.kai,
            "world_edit",
            json!({"project": "試作", "world_id": w, "base_generation": g, "request_id": id, "operations": [{"op": "group", "name": name}]}),
        )
    };
    let one = send("r1", "a", 1).unwrap();
    assert_eq!(send("r1", "a", 1).unwrap(), one, "再送は、世代が進んでいても同じ答え");
    assert_eq!(send("r1", "b", 1).unwrap_err().code, "idempotency_mismatch");
    assert_eq!(send("r2", "b", 1).unwrap_err().code, "conflict");
    assert_eq!(look(&b.kai, &w)["nodes"].as_array().unwrap().len(), 1);
    // 別の世界と造形の編集は、この世界の世代を進めない
    edit(&b.kai, &other, 1, json!([{"op": "group", "name": "x"}])).unwrap();
    cube(&b.kai, "車");
    send("r3", "c", 2).unwrap();
}

#[test]
fn undo_is_separate_for_each_world_and_for_modeling() {
    let b = bench();
    let (w, other) = (new_world(&b.kai), new_world(&b.kai));
    cube(&b.kai, "車");
    edit(&b.kai, &w, 1, json!([{"op": "group", "name": "a"}])).unwrap();
    edit(&b.kai, &other, 1, json!([{"op": "group", "name": "b"}])).unwrap();
    let step = |t: &str, w: &str, g: u64| call(&b.kai, t, json!({"project": "試作", "world_id": w, "base_generation": g}));
    step("world_undo", &w, 2).unwrap();
    let count = |w: &str| look(&b.kai, w)["nodes"].as_array().unwrap().len();
    assert_eq!((count(&w), count(&other)), (0, 1));
    assert_eq!(b.store.load().unwrap().state.nodes.len(), 1);
    b.kai.undo(&b.store, None).unwrap();
    assert_eq!((count(&w), count(&other)), (0, 1));
    step("world_redo", &w, 3).unwrap();
    assert_eq!(count(&w), 1);
    assert_eq!(step("world_redo", &w, 4).unwrap_err().code, "nothing_to_redo");
    assert_eq!(step("world_undo", &w, 1).unwrap_err().code, "conflict");
}

// Integrity: INV-001
#[test]
fn projects_without_a_world_stay_in_format_1() {
    let b = bench();
    let text = || std::fs::read_to_string(b.store.root().join("project.json")).unwrap();
    cube(&b.kai, "車");
    assert!(text().contains("\"format_version\": 1") && !b.store.root().join("worlds").exists());
    Store::open(b.store.root()).unwrap();
    assert!(!b.store.root().join("worlds").exists(), "開いただけでは何も足さない");
    new_world(&b.kai);
    assert!(text().contains("\"format_version\": 2"));
    // 世界の無い作品でも、形式 1 で読めないモデルを足せば 2 になる
    let b = bench();
    call(&b.kai, "mesh_create_primitive", json!({"project": "試作", "name": "木", "primitive": {"shape": "conifer", "height": 6}}))
        .unwrap();
    assert!(std::fs::read_to_string(b.store.root().join("project.json")).unwrap().contains("\"format_version\": 2"));
}

// Integrity: INV-001, INV-006
#[test]
fn models_are_copied_between_projects_with_their_origin() {
    let b = bench();
    let car = cube(&b.kai, "車");
    b.kai.create_project("別の作品").unwrap();
    let before = std::fs::read(b.store.root().join("project.json")).unwrap();
    let copy = || {
        call(&b.kai, "asset_copy", json!({"project": "別の作品", "from_project": "試作", "asset_id": car["asset_id"], "request_id": "c1"}))
    };
    let made = copy().unwrap();
    assert_eq!(copy().unwrap()["revision_id"], made["revision_id"], "再送しても 1 つ");
    assert_eq!(std::fs::read(b.store.root().join("project.json")).unwrap(), before);
    let v = call(&b.kai, "revision_inspect", json!({"project": "別の作品", "revision_id": made["revision_id"]})).unwrap();
    assert_eq!(v["revision"]["provenance"]["params"]["copied_from"]["revision_id"], car["revision_id"]);
    assert_eq!((&v["matches_record"], &v["revision"]["measurement"]["size"]), (&json!(true), &json!([2.0, 1.0, 4.0])));
    let e = call(&b.kai, "asset_copy", json!({"project": "別の作品", "from_project": "../外", "asset_id": car["asset_id"]})).unwrap_err();
    assert_eq!(e.code, "invalid_argument");
}

#[test]
fn only_the_default_procedural_atmosphere_is_shared_across_sessions() {
    use kai_core::world::{Environment, Haze, Hdri, HdriMode};
    let (a, b) = (bench(), bench());
    let first = a.kai.atmosphere(&a.store, &Environment::default()).unwrap();
    let display = Environment { exposure_ev: -1.0, haze: Some(Haze { visibility_km: 30.0, height_m: 1200.0 }), ..Environment::default() };
    let second = b.kai.atmosphere(&b.store, &display).unwrap();
    assert!(Arc::ptr_eq(&first, &second));
    assert!(Arc::ptr_eq(&first.background, &first.light_source));

    // 太陽の直達光だけを変え、空の積分と反射の全段を独立に再計算して照合する。
    let no_sun = Environment { sun_intensity: 0.0, ..Environment::default() };
    let other = b.kai.atmosphere(&b.store, &no_sun).unwrap();
    assert!(!Arc::ptr_eq(&first, &other));
    assert_ne!(first.key, other.key);
    assert_ne!(first.sun.irradiance, other.sun.irradiance);
    assert_eq!(first.sun.direction, other.sun.direction);
    assert!(first.background == other.background && first.lighting == other.lighting);

    // 既定の空が準備済みでも、指定した素材の不在を見逃さない。
    let hdri = Hdri { resource: format!("{}.hdr", "a".repeat(64)), mode: HdriMode::Lighting, rotation_deg: 0.0, intensity: 1.0 };
    assert!(b.kai.atmosphere(&b.store, &Environment { hdri: Some(hdri), ..display }).is_err());
}

// Integrity: INV-006, INV-008
#[test]
fn world_images_are_checked_when_registered_and_when_used() {
    let b = bench();
    let w = new_world(&b.kai);
    let sky = kai_core::geom::sky::EnvMap { width: 16, height: 8, data: vec![[0.2, 0.3, 0.5]; 128] };
    std::fs::write(b.store.root().join("imports/sky.hdr"), sky.write_hdr()).unwrap();
    std::fs::write(b.store.root().join("imports/bad.hdr"), b"#?RADIANCE\nbroken").unwrap();
    let add = |p: &str| call(&b.kai, "world_resource_import", json!({"project": "試作", "path": p}));
    let name = add("imports/sky.hdr").unwrap()["resource"].as_str().unwrap().to_string();
    assert_eq!(add("imports/bad.hdr").unwrap_err().code, "invalid_file");
    assert_eq!(add("../sky.hdr").unwrap_err().code, "path_denied");
    let up = |v: Value| v["light"]["sky_irradiance_kw_m2"][0].as_f64().unwrap();
    let use_it = |g, mode: &str| {
        edit(&b.kai, &w, g, json!([{"op": "set_environment", "environment": {"hdri": {"resource": name, "mode": mode}}}])).unwrap()
    };
    let computed = up(look(&b.kai, &w));
    use_it(1, "lighting");
    assert!((up(look(&b.kai, &w)) - 0.2 * std::f64::consts::PI).abs() < 0.02);
    // 背景だけのときは照明が変わらず、そう書いてある
    use_it(2, "backdrop");
    let v = look(&b.kai, &w);
    assert_eq!(up(v.clone()), computed);
    assert!(v["warnings"][0].as_str().unwrap().contains("照明には使っていません"));
    // 保存した後に書き換えられた画像は使わない
    std::fs::write(b.store.root().join("resources").join(&name), b"x").unwrap();
    let fresh = kai_core::Kai::new(b.kai.workspace.clone(), "cli");
    assert_eq!(call(&fresh, "world_inspect", json!({"project": "試作", "world_id": w})).unwrap_err().code, "corrupt");
}

#[test]
fn placing_follows_the_ground_and_groups_keep_positions() {
    let b = bench();
    let car = cube(&b.kai, "車");
    let w = new_world(&b.kai);
    let slope = json!({"op": "set_terrain", "terrain": {"size_m": 200, "cells": 32, "relief": {"kind": "slope", "grade_percent": 20, "direction_deg": 0}}});
    let done = edit(&b.kai, &w, 1, json!([slope, {"op": "place", "asset_id": car["asset_id"], "location": [0, 0, 10], "snap": "align"}, {"op": "place", "asset_id": car["asset_id"], "location": [5, 1.5, 10], "snap": "ground"}])).unwrap();
    let p = call(&b.kai, "world_probe", json!({"project": "試作", "world_id": w, "points": [[0, 10], [500, 0]]})).unwrap();
    assert!(
        (p["points"][0]["height_m"].as_f64().unwrap() - 2.0).abs() < 1e-4
            && (p["points"][0]["slope_deg"].as_f64().unwrap() - 11.31).abs() < 0.01
    );
    assert_eq!((&p["points"][0]["inside_terrain"], &p["points"][1]["inside_terrain"]), (&json!(true), &json!(false)));
    let v = look(&b.kai, &w);
    // 傾けた箱の底の中心が、ちょうど斜面の上にある
    let (at, tilt) = (&v["nodes"][0]["location"], v["nodes"][0]["rotation_deg"][0].as_f64().unwrap());
    let t = 11.31f64.to_radians();
    assert!((tilt.abs() - 11.31).abs() < 0.02 && (at[1].as_f64().unwrap() - (2.0 + 0.5 * t.cos())).abs() < 1e-3, "{v}");
    // 水平のまま置いた箱は、指定した分だけ浮く
    assert!((v["nodes"][1]["location"][1].as_f64().unwrap() - (2.0 + 1.5 + 0.5)).abs() < 1e-3);
    let place = |i: usize| look(&b.kai, &w)["nodes"][i]["world_size"].clone();
    let size = place(0);
    let g =
        edit(&b.kai, &w, 2, json!([{"op": "group", "name": "組", "location": [3, 0, 0], "children": [done["ids"][1], done["ids"][2]]}]))
            .unwrap();
    assert!((place(0)[0].as_f64().unwrap() - size[0].as_f64().unwrap()).abs() < 1e-5);
    let copy = edit(&b.kai, &w, 3, json!([{"op": "duplicate", "node_id": g["ids"][0], "offset": [20, 0, 0]}])).unwrap();
    let v = look(&b.kai, &w);
    assert_eq!(v["nodes"].as_array().unwrap().len(), 6, "まとまりは中身ごと複製する");
    assert_eq!(v["nodes"][4]["parent"], copy["ids"][0]);
    edit(&b.kai, &w, 4, json!([{"op": "remove", "id": g["ids"][0]}])).unwrap();
    let v = look(&b.kai, &w);
    assert!(
        (v["nodes"][0]["location"][2].as_f64().unwrap() - 10.0).abs() < 0.2 && v["nodes"][0]["parent"].is_null(),
        "外しても中身は動かない: {v}"
    );
}

#[test]
fn export_shares_shapes_and_reads_back() {
    let b = bench();
    let car = cube(&b.kai, "車");
    let w = new_world(&b.kai);
    let ops = json!([{"op": "set_scatter", "name": "箱", "asset_id": car["asset_id"], "rules": {"size": [300, 300], "spacing_m": 6, "scale": [1, 1]}},
        {"op": "set_camera", "name": "c", "location": [0, 5, 20], "look_at": [0, 0, 0]}]);
    edit(&b.kai, &w, 1, ops).unwrap();
    let r = call(&b.kai, "world_export", json!({"project": "試作", "world_id": w, "file": "w.glb"})).unwrap();
    let n = r["instances"].as_u64().unwrap();
    assert!(n > 500 && r["bytes"].as_u64().unwrap() < n * 400, "形は 1 つだけ書く: {r}");
    let back = kai_core::geom::glb::read(&std::fs::read(b.store.root().join("exports/w.glb")).unwrap()).unwrap();
    assert_eq!(back.parts.len() as u64, n);
    assert_eq!(
        call(&b.kai, "world_export", json!({"project": "試作", "world_id": w, "file": "w.glb"})).unwrap_err().code,
        "already_exists"
    );
}

// Integrity: INV-003, INV-004
#[test]
fn a_cycles_render_uses_the_version_it_was_asked_for() {
    let b = bench();
    let car = cube(&b.kai, "車");
    let w = new_world(&b.kai);
    let p: WorldRenderParams = serde_json::from_value(json!({"world_id": w, "width": 512, "height": 256})).unwrap();
    let e = b.kai.render_world(&b.store, p.clone(), JobOptions::default()).unwrap_err();
    assert_eq!(e.code, "invalid_argument", "カメラが無ければ始めない");
    edit(&b.kai, &w, 1, json!([{"op": "place", "asset_id": car["asset_id"]}, {"op": "set_camera", "name": "c", "location": [0, 5, 20], "look_at": [0, 0, 0]}])).unwrap();
    let opt = || JobOptions { request_id: Some("w1".into()), retry_of: None };
    let j = b.kai.render_world(&b.store, p.clone(), opt()).unwrap();
    edit(&b.kai, &w, 2, json!([{"op": "rename", "name": "後から変えた"}])).unwrap();
    assert_eq!(b.kai.render_world(&b.store, p.clone(), opt()).unwrap().id, j.id, "世界が進んでも、再送は同じジョブ");
    let other = WorldRenderParams { samples: 7, ..p };
    assert_eq!(b.kai.render_world(&b.store, other, opt()).unwrap_err().code, "idempotency_mismatch");
    let j = b.kai.wait_job(&b.store, &j.id, Duration::from_secs(20)).unwrap();
    assert_eq!(j.status, kai_core::job::JobStatus::Succeeded, "{:?}", j.error);
    assert_eq!(j.params["head"]["seq"], 1);
    let path = j.result.unwrap()["path"].as_str().unwrap().to_string();
    assert!(Path::new(b.store.root()).join(path).is_file());
}

// Integrity: INV-002
#[test]
fn editing_something_else_does_not_lose_the_way_back_to_a_damaged_world() {
    let b = bench();
    let (w, other) = (new_world(&b.kai), new_world(&b.kai));
    edit(&b.kai, &w, 1, json!([{"op": "rename", "name": "二"}])).unwrap();
    let last = std::fs::read_dir(b.store.root().join("worlds").join(&w)).unwrap().flatten().map(|e| e.path()).max().unwrap();
    std::fs::write(&last, b"{}").unwrap();
    // 壊れたことに気づかないまま、造形と別の世界を何度も直す
    cube(&b.kai, "車");
    edit(&b.kai, &other, 1, json!([{"op": "group", "name": "x"}])).unwrap();
    call(&b.kai, "world_undo", json!({"project": "試作", "world_id": other, "base_generation": 2})).unwrap();
    cube(&b.kai, "別の車");
    let v = look(&b.kai, &w);
    assert_eq!(v["name"], "峠");
    assert_eq!(v["warnings"].as_array().unwrap().len(), 1, "黙って戻さず、壊れていたことを伝える");
    // 直した後も、1 つ前の保存は開ける版を指す
    edit(&b.kai, &w, 2, json!([{"op": "rename", "name": "三"}])).unwrap();
    let bak: Value = serde_json::from_slice(&std::fs::read(b.store.root().join("project.json.bak")).unwrap()).unwrap();
    assert_eq!(bak["worlds"].as_array().unwrap().iter().find(|x| x["id"] == w.as_str()).unwrap()["head"]["seq"], 0);
}

#[test]
fn regrouping_and_ungrouping_keep_places_and_motion() {
    let b = bench();
    let car = cube(&b.kai, "車");
    let w = new_world(&b.kai);
    let place = |x: f64| json!({"op": "place", "asset_id": car["asset_id"], "location": [x, 0, 0]});
    let ids = edit(&b.kai, &w, 1, json!([place(2.0), {"op": "group", "name": "古い組"}])).unwrap()["ids"].clone();
    let (n, old) = (&ids[0], &ids[1]);
    edit(&b.kai, &w, 2, json!([{"op": "update", "node_id": n, "parent": old, "keyframes": [{"time": 0, "location": [2, 0, 0]}, {"time": 1, "location": [4, 0, 0]}]},
        {"op": "update", "node_id": old, "location": [10, 0, 0], "rotation_deg": [0, 90, 0], "scale": [2, 2, 2]}]))
    .unwrap();
    let at = |t: Option<f32>| {
        let s = b.kai.world(&b.store, &w).unwrap().1;
        kai_core::service::world_matrix(&s.nodes, n.as_str().unwrap(), t)
    };
    let before = [at(None), at(Some(0.0)), at(Some(1.0))];
    let same = |what: &str| {
        for (a, b) in before.iter().zip([at(None), at(Some(0.0)), at(Some(1.0))]) {
            assert!(a.abs_diff_eq(b, 1.0e-4), "{what}: {a} {b}");
        }
    };
    // 古い組から新しい組へ
    let g = edit(&b.kai, &w, 3, json!([{"op": "group", "name": "新しい組", "location": [1, 2, 3], "children": [n]}])).unwrap()["ids"][0]
        .clone();
    same("まとめ直す");
    edit(&b.kai, &w, 4, json!([{"op": "update", "node_id": g, "rotation_deg": [0, 0, 0]}, {"op": "remove", "id": g}])).unwrap();
    same("外す");
    // 位置・回転・拡大では表せないゆがみは、近い値に直さずに断る
    let e = edit(
        &b.kai,
        &w,
        5,
        json!([{"op": "update", "node_id": n, "parent": old, "rotation_deg": [0, 30, 0]},
        {"op": "update", "node_id": old, "scale": [1, 1, 5]}, {"op": "group", "name": "x", "children": [n]}]),
    )
    .unwrap_err();
    assert_eq!(e.code, "unsupported");
    // 動いている組から抜くと、動きを保てない
    let e = edit(&b.kai, &w, 5, json!([{"op": "update", "node_id": n, "parent": old},
        {"op": "update", "node_id": old, "keyframes": [{"time": 0, "location": [0, 0, 0]}, {"time": 1, "location": [9, 0, 0]}]}, {"op": "group", "name": "x", "children": [n]}]))
    .unwrap_err();
    assert_eq!(e.code, "unsupported");
}

// Integrity: INV-003
#[test]
fn world_edits_do_not_make_modeling_edits_conflict() {
    let b = bench();
    let car = cube(&b.kai, "車");
    let w = new_world(&b.kai);
    let seen = b.store.load().unwrap().project.generation;
    let stamp = b.store.stamp().unwrap();
    edit(&b.kai, &w, 1, json!([{"op": "group", "name": "a"}])).unwrap();
    assert_ne!(b.store.stamp().unwrap(), stamp, "開いたままの画面が、世界の変化に気づける");
    call(&b.kai, "world_undo", json!({"project": "試作", "world_id": w, "base_generation": 2})).unwrap();
    call(&b.kai, "world_redo", json!({"project": "試作", "world_id": w, "base_generation": 3})).unwrap();
    new_world(&b.kai);
    // 世界の編集の前に見ていた世代で、造形を直せる
    let revise = |g: u64| {
        call(
            &b.kai,
            "mesh_revise_primitive",
            json!({"project": "試作", "asset_id": car["asset_id"], "base_generation": g, "primitive": {"shape": "box", "size": [3, 1, 4]}}),
        )
    };
    revise(seen).unwrap();
    assert_eq!(revise(seen).unwrap_err().code, "conflict", "造形どうしの古い編集は、これまでどおり断る");
}

#[test]
fn a_duplicate_keeps_its_offset_while_moving() {
    let b = bench();
    let car = cube(&b.kai, "車");
    let w = new_world(&b.kai);
    let keys = json!([{"time": 0, "location": [0, 0, 0]}, {"time": 2, "location": [0, 0, 10]}]);
    let ids =
        edit(&b.kai, &w, 1, json!([{"op": "place", "asset_id": car["asset_id"]}, {"op": "group", "name": "組"}])).unwrap()["ids"].clone();
    edit(&b.kai, &w, 2, json!([{"op": "update", "node_id": ids[0], "parent": ids[1], "keyframes": keys}, {"op": "update", "node_id": ids[1], "keyframes": keys}])).unwrap();
    edit(&b.kai, &w, 3, json!([{"op": "duplicate", "node_id": ids[1], "offset": [5, 0, 0]}])).unwrap();
    let s = b.kai.world(&b.store, &w).unwrap().1;
    // 複製は [組, 中身] の順に並ぶ
    for (from, to) in [(1, 2), (0, 3)] {
        for t in [None, Some(0.0), Some(1.0), Some(2.0)] {
            let at = |i: usize| kai_core::service::world_matrix(&s.nodes, &s.nodes[i].id, t).w_axis.truncate();
            assert!((at(to) - at(from) - glam::Vec3::X * 5.0).length() < 1e-5, "{from} {t:?}: {} {}", at(from), at(to));
        }
    }
}

#[test]
fn a_moving_group_is_not_dissolved_while_it_carries_something() {
    let b = bench();
    let car = cube(&b.kai, "車");
    let w = new_world(&b.kai);
    let ids =
        edit(&b.kai, &w, 1, json!([{"op": "place", "asset_id": car["asset_id"]}, {"op": "group", "name": "組"}])).unwrap()["ids"].clone();
    let keys = json!([{"time": 0, "location": [0, 0, 0]}, {"time": 2, "location": [10, 0, 0]}]);
    edit(
        &b.kai,
        &w,
        2,
        json!([{"op": "update", "node_id": ids[0], "parent": ids[1]}, {"op": "update", "node_id": ids[1], "keyframes": keys}]),
    )
    .unwrap();
    let before = look(&b.kai, &w);
    let e = edit(&b.kai, &w, 3, json!([{"op": "remove", "id": ids[1]}])).unwrap_err();
    assert_eq!(e.code, "unsupported");
    assert_eq!(look(&b.kai, &w), before);
    // 中身ごと外すのは構わない。空になった組も外せる
    edit(&b.kai, &w, 3, json!([{"op": "remove", "id": ids[0]}, {"op": "remove", "id": ids[1]}])).unwrap();
    assert!(look(&b.kai, &w)["nodes"].as_array().unwrap().is_empty());
}

#[test]
fn removing_a_road_does_not_move_what_follows_another_road() {
    let b = bench();
    let post = cube(&b.kai, "柱");
    let w = new_world(&b.kai);
    let road = |x: f64| json!({"op": "set_road", "name": format!("道 {x}"), "road": {"points": [[x, -100], [x, 100]]}});
    let ids = edit(&b.kai, &w, 1, json!([road(-60.0), road(0.0), road(60.0),
        {"op": "set_scatter", "name": "柱", "asset_id": post["asset_id"], "rules": {"size": [400, 400], "spacing_m": 20, "along_road": {"road": 1, "offset_m": 1, "side": "left"}}}]))
    .unwrap()["ids"]
        .clone();
    let xs = || {
        let s = b.kai.world(&b.store, &w).unwrap().1;
        let f = b.kai.frame(&b.store, &s, None).unwrap();
        let batch = f.batches.iter().find(|b| b.owners.iter().any(|o| *o == ids[3])).unwrap();
        batch.worlds.iter().map(|m| m.w_axis.x).collect::<Vec<_>>()
    };
    let before = xs();
    assert!(before.len() > 5 && before.iter().all(|x| x.abs() < 10.0));
    edit(&b.kai, &w, 2, json!([{"op": "remove", "id": ids[0]}])).unwrap();
    assert_eq!(xs(), before, "前にある道を消しても、同じ道に沿ったまま");
    // 沿っている道そのものは、散布を残したまま消せない
    assert_eq!(edit(&b.kai, &w, 3, json!([{"op": "remove", "id": ids[1]}])).unwrap_err().code, "unsupported");
    edit(&b.kai, &w, 3, json!([{"op": "remove", "id": ids[2]}, {"op": "remove", "id": ids[3]}, {"op": "remove", "id": ids[1]}])).unwrap();
}

#[test]
fn many_nodes_are_placed_in_linear_time() {
    use kai_core::model::Node;
    use kai_core::service::{world_matrices, world_matrix};
    let node = |i: usize| Node {
        id: format!("n{i}"),
        name: String::new(),
        // 100 個ずつの鎖
        parent: (!i.is_multiple_of(100)).then(|| format!("n{}", i - 1)),
        asset: None,
        revision: None,
        transform: kai_core::geom::Transform { translation: [1.0, 0.0, 0.0], ..Default::default() },
        material: None,
        materials: vec![],
        visible: true,
        keyframes: vec![],
    };
    let mut nodes: Vec<Node> = (0..5000).map(node).collect();
    // 親が後ろに並んでいても、循環していても答えを返す
    nodes.reverse();
    let t = std::time::Instant::now();
    let all = world_matrices(&nodes, None);
    assert!(t.elapsed() < Duration::from_millis(200), "{:?}", t.elapsed());
    for id in ["n0", "n99", "n4242"] {
        assert_eq!(all[id], world_matrix(&nodes, id, None));
    }
    nodes[4999].parent = Some("n5".into());
    assert_eq!(world_matrices(&nodes, None).len(), 5000);
}

/// 渡された世界を覚えるだけの描画。
#[derive(Default)]
struct Recorder(std::sync::Mutex<Vec<bool>>);
impl kai_core::PreviewRenderer for Recorder {
    fn render(&self, _: &kai_core::PreviewRequest) -> kai_core::Result<Vec<u8>> {
        unreachable!()
    }
    fn shader(&self) -> &'static str {
        ""
    }
    fn render_world(&self, r: &kai_core::world::WorldRequest) -> kai_core::Result<kai_core::world::WorldImage> {
        self.0.lock().unwrap().push(r.frame.batches.iter().any(|b| b.far.is_some()));
        let linear = r.linear.then(|| vec![[0.1; 3]; (r.width * r.height) as usize]);
        Ok(kai_core::world::WorldImage { png: b"\x89PNG fake".to_vec(), linear, stats: json!({}), problems: vec![] })
    }
}

// Integrity: INV-008
#[test]
fn the_cycles_comparison_draws_the_same_shapes_on_both_sides() {
    let b = bench();
    let seen = Arc::new(Recorder::default());
    let kai = b.kai.clone().with_renderer(seen.clone());
    let tree =
        call(&kai, "mesh_create_primitive", json!({"project": "試作", "name": "木", "primitive": {"shape": "conifer", "height": 6}}))
            .unwrap();
    let w = new_world(&kai);
    edit(&kai, &w, 1, json!([{"op": "place", "asset_id": tree["asset_id"]}, {"op": "set_camera", "name": "c", "location": [0, 5, 200], "look_at": [0, 0, 0]}])).unwrap();
    call(&kai, "world_capture", json!({"project": "試作", "world_id": w})).unwrap();
    let j = call(&kai, "world_render", json!({"project": "試作", "world_id": w, "width": 512, "height": 256, "wait_seconds": 20})).unwrap();
    assert_eq!(j["status"], "succeeded", "{j}");
    // ふだんの絵は遠くの木を粗くしてよいが、比べるときは Cycles に渡したのと同じ形で描く
    assert_eq!(*seen.0.lock().unwrap(), [true, false]);
}

// Integrity: INV-001, INV-009, INV-013
#[test]
fn history_follows_the_current_branch_without_changing_the_scene_or_world() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let car = cube(k, "車");
    edit(k, &w, 1, json!([{"op":"place","asset_id":car["asset_id"]}])).unwrap();
    edit(k, &w, 2, json!([{"op":"rename","name":"坂道"}])).unwrap();
    k.step_world(&b.store, &w, Some(3), false).unwrap();
    k.step_world(&b.store, &w, Some(4), false).unwrap();
    let before = b.store.load().unwrap().project;
    let h = call(k, "edit_history", json!({"project":"試作","world_id":w})).unwrap();
    assert_eq!(h, json!(k.edit_history(&b.store, Some(&w)).unwrap()));
    assert_eq!(h["generation"], 5);
    assert_eq!(h["current"]["seq"], 0);
    assert_eq!(h["past"], json!([]));
    assert_eq!(h["redo"][0]["seq"], 1);
    assert_eq!(h["redo"][1]["seq"], 2);
    let scene = call(k, "edit_history", json!({"project":"試作"})).unwrap();
    assert_eq!(scene, json!(k.edit_history(&b.store, None).unwrap()));
    assert_eq!(scene["current"]["seq"], 1);
    assert_eq!(scene["past"][0]["seq"], 0);
    assert_eq!(scene["redo"], json!([]));
    assert!(call(k, "edit_history", json!({"project":"試作","world_id":"../試作"})).is_err());
    assert!(call(k, "edit_history", json!({"project":"試作","path":"other"})).is_err());
    assert_eq!(before, b.store.load().unwrap().project);
    // やり直しを 1 回した先から分岐。捨てた操作を版番号だけで混ぜない。
    k.step_world(&b.store, &w, Some(5), true).unwrap();
    edit(k, &w, 6, json!([{"op":"rename","name":"見晴台"}])).unwrap();
    let h = k.edit_history(&b.store, Some(&w)).unwrap();
    assert!(h.redo.is_empty());
    assert_eq!(h.current.seq, 3);
    assert_eq!(h.past.iter().map(|r| r.seq).collect::<Vec<_>>(), [1, 0]);
}

// Integrity: INV-001, INV-009
#[test]
fn history_bounds_and_checks_the_records_it_reads() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    for g in 1..=18 {
        edit(k, &w, g, json!([{"op":"rename","name":format!("広場 {g}")}])).unwrap();
    }
    let h = k.edit_history(&b.store, Some(&w)).unwrap();
    assert_eq!((h.past.len(), h.more_past, h.more_redo), (15, true, false));
    assert_eq!(h.past[14].seq, 3);
    for g in 19..=36 {
        k.step_world(&b.store, &w, Some(g), false).unwrap();
    }
    let h = k.edit_history(&b.store, Some(&w)).unwrap();
    assert_eq!((h.redo.len(), h.more_past, h.more_redo), (16, false, true));
    assert_eq!(h.redo[15].seq, 16);
    let before = b.store.load().unwrap().project;
    std::fs::write(b.store.root().join(format!("worlds/{w}/000004.json")), b"{}").unwrap();
    assert_eq!(k.edit_history(&b.store, Some(&w)).unwrap_err().code, "corrupt");
    assert_eq!(b.store.load().unwrap().project, before);
}

// Integrity: INV-024
#[test]
fn still_quality_preserves_camera_time_and_refuses_stale_world() {
    let b = bench();
    let seen = Arc::new(Recorder::default());
    let kai = b.kai.clone().with_renderer(seen.clone());
    let w = new_world(&kai);
    let camera = json!({"op":"set_camera","name":"追従","location":[1,3,8],"look_at":[0,0,0]});
    edit(&kai, &w, 1, json!([camera])).unwrap();
    let c = look(&kai, &w)["cameras"][0]["id"].clone();
    assert!(c.is_string());
    let params = json!({"project":"試作","world_id":w,"base_generation":2,"time":0.0});
    let capture = |quality: &str| {
        let mut p = params.clone();
        p["quality"] = json!(quality);
        call(&kai, "world_capture", p)
    };
    for q in ["draft", "standard", "high"] {
        let got = capture(q).unwrap();
        assert_eq!(got["camera_id"], c);
        assert_eq!(got["generation"], 2);
        assert_eq!(got["time"], 0.0);
        assert_eq!(got["quality"], q);
    }
    let mut eye = params.clone();
    eye["eye"] = json!([0, 3, 8]);
    eye["look_at"] = json!([0, 0, 0]);
    assert!(call(&kai, "world_capture", eye).unwrap()["camera_id"].is_null());
    edit(&kai, &w, 2, json!([{"op":"set_camera","name":"別の構図","location":[2,3,5],"look_at":[0,0,0]}])).unwrap();
    assert_eq!(capture("high").unwrap_err().code, "conflict");
    assert_eq!(seen.0.lock().unwrap().len(), 4);
}

// Integrity: INV-024
#[test]
fn shot_plan_projects_the_requested_frame_and_samples_focus_in_diopters() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    edit(
        k,
        &w,
        1,
        json!([{"op":"set_camera","name":"試写","location":[0,0,3],"focal_length_mm":24,"sensor_height_mm":24,
        "keyframes":[{"time":0,"location":[0,0,2]},{"time":2,"location":[0,0,4]}]}]),
    )
    .unwrap();
    let mut p = json!({"project":"試作","world_id":w,"camera_id":look(k,&w)["active_camera"],"base_generation":2,
        "width":2000,"height":1000,"time":0,"target_m":[1,0.5,0],"fps":24,"shutter_deg":180,
        "lens":{"f_stop":3,"focus_distance_m":1},"rack":{"start":0,"end":2,"to_m":3}});
    let before = b.store.load().unwrap().project;
    let plan = |v: &Value| call(k, "world_plan_shot", v.clone());
    let r = plan(&p).unwrap();
    assert_eq!(r["plan"]["camera_id"], p["camera_id"]);
    assert_eq!(r["head"]["sha256"], before.worlds[0].head.sha256);
    assert_eq!(r["plan"]["time"], 0.);
    assert_eq!(r["horizontal_fov_deg"], 90.);
    assert_eq!(r["target_px"], json!([1500., 250.]));
    assert_eq!(r["suggested_focus_m"], 2.);
    assert_eq!(r["blur_diameter_px"], 4.);
    assert_eq!(r["dof_near_m"], 8. / 9.);
    assert_eq!(r["dof_far_m"], 8. / 7.);
    assert_eq!(r["shutter_s"], 1. / 48.);
    p["time"] = json!(1);
    assert_eq!(plan(&p).unwrap()["lens"]["focus_distance_m"], 1.5);
    p["time"] = json!(2);
    assert_eq!(plan(&p).unwrap()["lens"]["focus_distance_m"], 3.);
    p.as_object_mut().unwrap().remove("time");
    assert_eq!(plan(&p).unwrap_err().code, "invalid_argument");
    p.as_object_mut().unwrap().remove("rack");
    p["target_m"] = json!([3, 0, 0]);
    let edge = plan(&p).unwrap();
    assert_eq!(edge["depth_m"], 3.);
    assert_eq!(edge["in_frame"], false);
    assert!(edge["suggested_focus_m"].is_null());
    p["target_m"] = json!([0, 0, 4]);
    assert!(plan(&p).unwrap()["target_px"].is_null());
    p["lens"]["focus_distance_m"] = json!(50);
    assert!(plan(&p).unwrap()["dof_far_m"].is_null());
    p["base_generation"] = json!(1);
    assert_eq!(plan(&p).unwrap_err().code, "conflict");
    assert_eq!(b.store.load().unwrap().project, before);
    assert!(b.store.jobs().unwrap().is_empty());
}

// Integrity: INV-024
#[test]
fn new_shots_reject_recovered_worlds_in_both_renderers() {
    let b = bench();
    let seen = Arc::new(Recorder::default());
    let kai = b.kai.clone().with_renderer(seen.clone());
    let w = new_world(&kai);
    edit(&kai, &w, 1, json!([{"op":"set_camera","name":"元のカメラ","location":[1,3,8]}])).unwrap();
    edit(&kai, &w, 2, json!([{"op":"rename","name":"最新版"}])).unwrap();
    let (at, _, _) = kai.world(&b.store, &w).unwrap();
    std::fs::write(b.store.root().join(format!("worlds/{w}/{:06}.json", at.head.seq)), b"{}").unwrap();
    let opened = look(&kai, &w);
    assert_eq!(opened["generation"], 3);
    assert_eq!(opened["name"], "峠");
    let mut p = json!({"project":"試作","world_id":w,"base_generation":3});
    assert_eq!(call(&kai, "world_capture", p.clone()).unwrap_err().code, "corrupt");
    p["lens"] = json!({"focus_distance_m":3, "f_stop":2});
    let mut plan = p.clone();
    plan.as_object_mut().unwrap().extend(
        json!({"camera_id":"x","width":640,"height":360,
        "fps":24,"shutter_deg":180,"target_m":[0,0,0]})
        .as_object()
        .unwrap()
        .clone(),
    );
    assert_eq!(call(&kai, "world_plan_shot", plan).unwrap_err().code, "corrupt");
    assert_eq!(call(&kai, "world_render", p).unwrap_err().code, "corrupt");
    assert!(seen.0.lock().unwrap().is_empty());
    assert!(b.store.jobs().unwrap().is_empty());
}

// Integrity: INV-008
#[test]
fn cine_frame_rechecks_cached_geometry_before_publishing() {
    let b = bench();
    let w = new_world(&b.kai);
    let wall = cube(&b.kai, "壁");
    let stone = call(
        &b.kai,
        "mesh_detail",
        json!({"project":"試作","name":"石","revision_id":wall["revision_id"],
        "rule":{"kind":"stone","spacing_m":0.4}}),
    )
    .unwrap();
    edit(
        &b.kai,
        &w,
        1,
        json!([{"op":"place","asset_id":wall["asset_id"]},{"op":"place","asset_id":stone["asset_id"]},
        {"op":"set_camera","name":"望遠","location":[0,1,6]}]),
    )
    .unwrap();
    let (_, state, _) = b.kai.world(&b.store, &w).unwrap();
    assert_eq!(b.kai.frame(&b.store, &state, None).unwrap().instances, 2);
    let rev = b.store.revision(stone["revision_id"].as_str().unwrap()).unwrap();
    let file = b.store.revision_file(&rev, kai_core::model::FileRole::Display).unwrap();
    std::fs::write(file, b"broken").unwrap();
    let p = serde_json::from_value(json!({"world_id":w,"base_generation":2,"width":128,"height":64,
        "lens":{"focus_distance_m":6,"f_stop":2}}))
    .unwrap();
    let j = b.kai.render_world(&b.store, p, JobOptions::default()).unwrap();
    let done = b.kai.wait_job(&b.store, &j.id, Duration::from_secs(20)).unwrap();
    assert_eq!(done.status, kai_core::job::JobStatus::Failed);
    assert_eq!(done.error.unwrap().code, "corrupt");
    assert!(done.result.is_none());
    assert!(std::fs::read_dir(b.store.root().join("exports")).unwrap().next().is_none());
}

// Integrity: INV-003, INV-004
#[test]
fn cine_frame_pins_the_world_and_replays_only_the_same_shot() {
    let b = bench();
    let w = new_world(&b.kai);
    let car = cube(&b.kai, "荷車");
    edit(&b.kai, &w, 1, json!([
        {"op": "place", "asset_id": car["asset_id"]},
        {"op": "set_camera", "name": "移動", "location": [0, 1, 10], "sensor_height_mm": 20,
            "focal_length_mm": 85, "near_m": 0.02, "keyframes": [{"time": 0, "location": [0, 1, 6]}, {"time": 1, "location": [0, 1, 4]}]}
    ])).unwrap();
    let shot = json!({"project": "試作", "world_id": w, "base_generation": 2, "time": 0.5,
        "width": 256, "height": 128, "samples": 16, "cpu": true, "request_id": "shot-12",
        "lens": {"f_stop": 2.0, "focus_distance_m": 5.0, "aperture_blades": 7}});
    let submit = |v: Value| call(&b.kai, "world_render", v);
    for (k, v) in [
        ("f_stop", 0.0),
        ("f_stop", 65.0),
        ("focus_distance_m", 0.08),
        ("focus_distance_m", 100_001.0),
        ("aperture_blades", 2.0),
        ("aperture_blades", 17.0),
    ] {
        let mut bad = shot.clone();
        bad["lens"][k] = if k == "aperture_blades" { json!(v as u32) } else { json!(v) };
        assert_eq!(submit(bad).unwrap_err().code, "invalid_argument");
    }
    assert!(b.store.jobs().unwrap().is_empty());
    let before = b.store.load().unwrap().project;
    let j = submit(shot.clone()).unwrap();
    assert_eq!(before, b.store.load().unwrap().project);
    edit(&b.kai, &w, 2, json!([{"op": "rename", "name": "別の世代"}])).unwrap();
    assert_eq!(submit(shot.clone()).unwrap()["id"], j["id"]);
    let mut changed = shot.clone();
    changed["lens"]["focus_distance_m"] = json!(4);
    assert_eq!(submit(changed).unwrap_err().code, "idempotency_mismatch");
    let mut next = shot.clone();
    next["time"] = json!(0.541);
    next["request_id"] = json!("shot-13");
    assert_eq!(submit(next).unwrap_err().code, "conflict");
    let id = j["id"].as_str().unwrap();
    let job = b.kai.wait_job(&b.store, id, Duration::from_secs(20)).unwrap();
    let result = job.result.unwrap_or_else(|| panic!("{:?}", job.error));
    assert_eq!(result["generation"], 2);
    assert_eq!(result["time"], 0.5);
    assert_eq!(result["lens"], shot["lens"]);
    assert_eq!(result["camera"]["location"], json!([0.0, 1.0, 5.0]));
    assert_eq!(result["camera"]["focal_length_mm"], 85.0);
    assert_eq!(result["camera"]["sensor_height_mm"], 20.0);
    assert!(result.get("difference").is_none() && result.get("kai_path").is_none());
    let req: Value = serde_json::from_slice(&std::fs::read(b.store.path(&format!("jobs/{id}/request.json")).unwrap()).unwrap()).unwrap();
    assert_eq!(req["camera"], result["camera"]);
    assert_eq!(req["lens"], shot["lens"]);
    assert_eq!(req["cpu"], true);
    let path = result["path"].as_str().unwrap();
    assert!(path.starts_with("exports/") && path.ends_with(".png"));
    let bytes = std::fs::read(b.store.path(path).unwrap()).unwrap();
    assert_eq!(result["sha256"], kai_core::store::sha256(&bytes));
    assert_eq!(result["bytes"], bytes.len());
    assert_eq!(b.store.jobs().unwrap().len(), 1);
}

// Integrity: INV-001, INV-003, INV-005, INV-007, INV-013
#[test]
fn unreal_transfer_pins_the_pose_and_measures_without_changing_the_world() {
    let b = bench();
    let asset = cube(&b.kai, "石");
    let w = new_world(&b.kai);
    let ids = edit(
        &b.kai,
        &w,
        1,
        json!([
            {"op":"place","asset_id":asset["asset_id"], "location":[1,2,3]},
            {"op":"set_camera","name":"望遠","location":[0,2,10],"focal_length_mm":85},
            {"op":"group","name":"親","location":[0,1,0]}
        ]),
    )
    .unwrap()["ids"]
        .clone();
    edit(
        &b.kai,
        &w,
        2,
        json!([{"op":"update","node_id":ids[0],"parent":ids[2],"keyframes":[
        {"time":0,"location":[1,2,3]},{"time":2,"location":[3,2,3]}]}]),
    )
    .unwrap();
    let before = b.store.load().unwrap().project;
    let export = |g| call(&b.kai, "world_unreal_export", json!({"project":"試作","world_id":w,"base_generation":g,"time":1.0}));
    assert_eq!(export(2).unwrap_err().code, "conflict");
    assert!(b.kai.export_unreal(&b.store, &w, 3, Some(f32::NAN)).is_err());
    let r = export(3).unwrap();
    assert_ne!(r["path"], export(3).unwrap()["path"]);
    let manifest = b.store.path(r["path"].as_str().unwrap()).unwrap();
    let data = std::fs::read(&manifest).unwrap();
    assert_eq!(kai_core::store::sha256(&data), r["transfer_id"].as_str().unwrap());
    let m: Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(m["nodes"][0]["parent"], ids[2]);
    assert_eq!(m["nodes"][0]["revision"], asset["revision_id"]);
    assert_eq!(m["nodes"][0]["keyframes"].as_array().unwrap().len(), 2);
    assert_eq!(m["cameras"][0]["focal_length_mm"], 85.0);
    assert_eq!(m["actors"][1]["owner"], ids[1]);
    let a = &m["actors"][0];
    assert_eq!(a["owner"], ids[0]);
    assert_eq!(a["origin_cm"], json!([-300.0, 200.0, 300.0]));
    assert_eq!(a["size_cm"], json!([400.0, 200.0, 100.0]));
    let glb = std::fs::read(b.store.path(r["glb"].as_str().unwrap()).unwrap()).unwrap();
    let model = kai_core::geom::glb::read(&glb).unwrap();
    let bounds = kai_core::geom::measure::measure(&model).bounds.unwrap();
    assert_eq!(bounds.center().to_array(), [2.0, 3.0, 3.0]);
    let result = manifest.with_file_name("result.json");
    let report = json!({"format":"kai.unreal.result.v1","transfer_id":r["transfer_id"],"glb_sha256":r["sha256"],
        "actors":[{"index":0,"label":a["label"],"origin_cm":[-300,202,300],"size_cm":[400,200,100]}]});
    std::fs::write(&result, report.to_string()).unwrap();
    let inspect = || call(&b.kai, "world_unreal_inspect", json!({"project":"試作","world_id":w,"transfer_id":r["transfer_id"]}));
    let check = inspect().unwrap();
    assert_eq!(check["matched"], 1);
    assert_eq!(check["unmatched"], 1);
    assert_eq!(check["max_axis_delta_cm"], 2.0);
    assert_eq!(check["cameras_unmeasured"], 1);
    let target = &m["camera_targets"][0];
    assert_eq!(target["index"], 1);
    assert_eq!(target["forward"], json!([1.0, 0.0, 0.0]));
    assert_eq!(target["up"], json!([0.0, 0.0, 1.0]));
    let height = target["sensor_height_mm"].as_f64().unwrap();
    let vfov = 2.0 * (height / 170.0).atan().to_degrees();
    let hfov = 2.0 * (height * 16.0 / 9.0 / 170.0).atan().to_degrees();
    let mut measured = report.clone();
    let camera = &m["actors"][1];
    measured["actors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"index":1,"label":camera["label"],"origin_cm":camera["origin_cm"],"size_cm":null}));
    let cine = json!({"origin_cm":camera["origin_cm"],"forward":[1,0,0],"up":[0,0,1],"vfov_deg":vfov,"hfov_deg":hfov});
    let mut raw = cine.clone();
    raw["up"] = json!([0, 1, 0]);
    raw["vfov_deg"] = json!(vfov + 5.0);
    measured["cameras"] = json!([{"index":1,"label":camera["label"],"import":raw,"cine":cine}]);
    std::fs::write(&result, measured.to_string()).unwrap();
    let check = inspect().unwrap();
    assert_eq!(check["cameras_unmeasured"], 0);
    let comparison = &check["cameras"][0];
    assert_eq!(comparison["owner"], ids[1]);
    assert!((comparison["import"]["up_deg"].as_f64().unwrap() - 90.0).abs() < 0.001);
    assert!((comparison["import"]["vfov_delta_deg"].as_f64().unwrap() - 5.0).abs() < 0.001);
    for field in ["up_deg", "forward_deg", "vfov_delta_deg", "hfov_delta_deg"] {
        assert!(comparison["cine"][field].as_f64().unwrap().abs() < 0.001);
    }
    measured["cameras"][0]["cine"]["up"] = json!([1, 0, 0]);
    std::fs::write(&result, measured.to_string()).unwrap();
    assert_eq!(inspect().unwrap_err().code, "corrupt");
    let mut repeated = report.clone();
    repeated["actors"].as_array_mut().unwrap().push(report["actors"][0].clone());
    std::fs::write(&result, repeated.to_string()).unwrap();
    assert_eq!(inspect().unwrap_err().code, "corrupt");
    std::fs::write(&result, report.to_string()).unwrap();
    assert_eq!(b.store.load().unwrap().project, before);
    edit(&b.kai, &w, 3, json!([{"op":"group","name":"追加"}])).unwrap();
    assert_eq!(inspect().unwrap_err().code, "conflict");
}

// Integrity: INV-006, INV-008
#[test]
fn unreal_check_refuses_paths_and_altered_packages() {
    let b = bench();
    let asset = cube(&b.kai, "石");
    let w = new_world(&b.kai);
    edit(&b.kai, &w, 1, json!([{"op":"place","asset_id":asset["asset_id"]}])).unwrap();
    let r = b.kai.export_unreal(&b.store, &w, 2, None).unwrap();
    let inspect = |id| b.kai.inspect_unreal(&b.store, &w, id).unwrap_err().code;
    let id = r["transfer_id"].as_str().unwrap();
    assert_eq!(inspect("../other"), "invalid_argument");
    assert_eq!(inspect(id), "not_found");
    std::fs::write(b.store.path(r["glb"].as_str().unwrap()).unwrap(), b"changed").unwrap();
    assert_eq!(inspect(id), "corrupt");
    std::fs::write(b.store.path(r["path"].as_str().unwrap()).unwrap(), b"{}").unwrap();
    assert_eq!(inspect(id), "corrupt");
}

// Integrity: INV-013
#[test]
fn motion_preview_and_reuse_are_atomic_and_keep_pinned_models() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let item = cube(k, "翼腕");
    let op = json!({"op":"place","asset_id":item["asset_id"],"location":[1,2,3],"scale":[1.4,1,1]});
    let made = edit(k, &w, 1, json!([op, op])).unwrap();
    let (l, r) = (&made["ids"][0], &made["ids"][1]);
    let plan = json!({"node_id":l,"clip":"flap","start":1,"seconds":2,"cycles":2,"degrees":-28});
    let query = |plan: &Value| call(k, "world_motion", json!({"project":"試作","world_id":w,"preview":plan}));
    let view = query(&plan).unwrap();
    assert_eq!(view["generation"], 2);
    assert_eq!(view["preview"]["after"], 11);
    assert_eq!(view["preview"]["before"], 0);
    assert_eq!(view["preview"]["revision_id"], item["revision_id"]);
    let mut apply = plan.clone();
    apply["op"] = json!("apply_motion");
    let mut copy = json!({"op":"apply_motion","node_id":r,"clip":"reuse","source_id":l,"seconds":4});
    assert!(edit(k, &w, 2, json!([apply, apply])).is_err());
    assert_eq!(look(k, &w)["generation"], 2);
    assert!(edit(k, &w, 1, json!([apply])).is_err());
    edit(k, &w, 2, json!([apply, copy])).unwrap();
    let snap = || call(k, "world_inspect", json!({"project":"試作","world_id":w,"include_keyframes":true})).unwrap();
    let after = snap();
    let motions = &after["motions"];
    let a = &motions[l.as_str().unwrap()];
    let c = &motions[r.as_str().unwrap()];
    assert_eq!(a, &view["preview"]["keys"]);
    assert_eq!(c[10]["time"], 4.0);
    assert!((c[1]["rotation_deg"][2].as_f64().unwrap() + 28.).abs() < 1e-4);
    assert_eq!(c[0]["location"], json!([1., 2., 3.]));
    assert_eq!(c[0]["scale"], c[10]["scale"]);
    assert_eq!(after["nodes"][1]["revision_id"], item["revision_id"]);
    copy["overlay"] = json!(true);
    copy["source_id"] = r.clone();
    assert!(edit(k, &w, 3, json!([copy])).is_err());
    assert!(query(&plan).is_err());
    let mut layer = plan.clone();
    layer["overlay"] = json!(true);
    layer["degrees"] = json!(28);
    let trial = query(&layer).unwrap();
    assert!(trial["preview"]["keys"][1]["rotation_deg"][2].as_f64().unwrap().abs() < 1e-4);
    call(k, "world_undo", json!({"project":"試作","world_id":w,"base_generation":3})).unwrap();
    assert_eq!(snap()["motions"], json!({}));
    call(k, "world_redo", json!({"project":"試作","world_id":w,"base_generation":4})).unwrap();
    assert_eq!(snap()["motions"], *motions);
}

#[test]
fn motion_rejects_aliased_times_and_invalid_parameters() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let id = edit(k, &w, 1, json!([{"op":"group","name":"尾"}])).unwrap()["ids"][0].clone();
    for params in [
        json!({"cycles":0}),
        json!({"degrees":121}),
        json!({"degrees":0}),
        json!({"source_id":"missing"}),
        json!({"start":86399.,"cycles":120}),
        json!({"seconds":0.01}),
        json!({"clip":"reuse"}),
        json!({"overlay":"yes"}),
    ] {
        let mut op = json!({"op":"apply_motion","clip":"sweep","node_id":id,"seconds":0.1});
        op.as_object_mut().unwrap().extend(params.as_object().unwrap().clone());
        assert!(edit(k, &w, 2, json!([op])).is_err());
    }
    assert_eq!(look(k, &w)["generation"], 2);
}

// Integrity: INV-013
#[test]
fn recovered_world_is_never_used_for_motion_preview_or_apply() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let n = edit(k, &w, 1, json!([{"op":"group","name":"腕"}])).unwrap()["ids"][0].clone();
    edit(k, &w, 2, json!([{"op":"update","node_id":n,"rotation_deg":[0,50,0]}])).unwrap();
    let mut plan = json!({"node_id":n,"clip":"flap","seconds":2});
    let preview = |p: &Value| call(k, "world_motion", json!({"project":"試作","world_id":w,"preview":p}));
    assert_eq!(preview(&plan).unwrap()["generation"], 3);
    let (at, _, _) = k.world(&b.store, &w).unwrap();
    std::fs::write(b.store.root().join(format!("worlds/{w}/{:06}.json", at.head.seq)), b"{}").unwrap();
    assert_eq!(preview(&plan).unwrap_err().code, "corrupt");
    plan["op"] = json!("apply_motion");
    assert_eq!(edit(k, &w, 3, json!([plan])).unwrap_err().code, "corrupt");
    assert_eq!(look(k, &w)["generation"], 3);
}

#[test]
fn unusable_sources_and_excessive_expansion_leave_no_keys() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let made = edit(k, &w, 1, json!([{"op":"group","name":"移動だけ"},{"op":"group","name":"翼"}])).unwrap();
    let (a, c) = (&made["ids"][0], &made["ids"][1]);
    edit(k, &w, 2, json!([{"op":"update","node_id":a,"keyframes":[{"time":0,"location":[0,0,0]},{"time":1,"location":[1,0,0]}]}])).unwrap();
    let list = call(k, "world_motion", json!({"project":"試作","world_id":w})).unwrap();
    assert_eq!(list["sources"], json!([]));
    assert_eq!(
        edit(k, &w, 3, json!([{"op":"apply_motion","clip":"reuse","node_id":c,"source_id":a,"seconds":1}])).unwrap_err().code,
        "invalid_argument"
    );
    let batch = vec![json!({"op":"apply_motion","node_id":c,"clip":"sway","seconds":120,"cycles":120,"overlay":true}); 28];
    assert_eq!(edit(k, &w, 3, json!(batch)).unwrap_err().code, "limit_exceeded");
    let after = look(k, &w);
    assert_eq!(after["generation"], 3);
    assert_eq!(after["nodes"][1]["keyframes"], 0);
}

// Integrity: INV-013
#[test]
fn sequencer_bakes_parent_motion_camera_and_positive_scale_in_the_same_frames() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let item = cube(k, "翼の骨");
    let ids = edit(
        k,
        &w,
        1,
        json!([
            {"op":"group","name":"飛行"},
            {"op":"set_camera","name":"追従","location":[0,0,8],"keyframes":[{"time":0,"location":[0,0,8]},{"time":1,"location":[0,0,6]}]}
        ]),
    )
    .unwrap()["ids"]
        .clone();
    edit(
        k,
        &w,
        2,
        json!([
            {"op":"update","node_id":ids[0],"keyframes":[{"time":0,"location":[0,0,0]},{"time":1,"location":[2,0,0]}]},
            {"op":"place","asset_id":item["asset_id"],"location":[1,2,3],"scale":[2,3,4],"parent":ids[0]}
        ]),
    )
    .unwrap();
    let mut p = json!({"project":"試作","world_id":w,"base_generation":3,"sequence":{"camera_id":ids[1],"start":0,"end":1,"fps":30}});
    let export = |p: &Value| call(k, "world_unreal_export", p.clone());
    let v = export(&p).unwrap();
    let m: Value = serde_json::from_slice(&std::fs::read(b.store.path(v["path"].as_str().unwrap()).unwrap()).unwrap()).unwrap();
    let seq = &m["sequence"];
    assert_eq!(seq["frames"], 30);
    assert_eq!(seq["tracks"].as_array().unwrap().len(), 2);
    assert_eq!(seq["tracks"][0]["label"], "KaiCamera000000");
    assert_eq!(seq["tracks"][0]["samples"][15][0], -700.0);
    assert_eq!(seq["tracks"][1]["samples"][15], json!([-300., 200., 200., 0., 1., 0., 0., 0., 1., 2., 4., 3.]));
    assert_eq!(seq["tracks"][1]["samples"].as_array().unwrap().len(), 30);
    assert_eq!(look(k, &w)["generation"], 3);
    p["time"] = json!(0.);
    assert!(export(&p).is_err());
    p.as_object_mut().unwrap().remove("time");
    p["sequence"]["end"] = json!(121.);
    assert_eq!(export(&p).unwrap_err().code, "limit_exceeded");
    p["sequence"]["end"] = json!(1.);
    edit(k, &w, 3, json!([{"op":"update","node_id":ids[0],"keyframes":[{"time":0,"location":[0,0,0],"scale":[-1,1,1]}]}])).unwrap();
    assert_eq!(export(&p).unwrap_err().code, "conflict");
    p["base_generation"] = json!(4);
    assert_eq!(export(&p).unwrap_err().code, "invalid_argument");
}

#[test]
fn sequencer_does_not_silently_approximate_a_sheared_static_mesh() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let item = cube(k, "梁");
    let ids = edit(
        k,
        &w,
        1,
        json!([
            {"op":"group","name":"建物"},
            {"op":"set_camera","name":"全景","location":[0,0,8]}
        ]),
    )
    .unwrap()["ids"]
        .clone();
    edit(
        k,
        &w,
        2,
        json!([
            {"op":"update","node_id":ids[0],"scale":[2,1,1]},
            {"op":"place","asset_id":item["asset_id"],"rotation_deg":[0,45,0],"parent":ids[0]}
        ]),
    )
    .unwrap();
    let p = json!({"project":"試作","world_id":w,"base_generation":3,"sequence":{"camera_id":ids[1],"start":0,"end":1,"fps":30}});
    let error = call(k, "world_unreal_export", p).unwrap_err();
    assert_eq!(error.code, "invalid_argument");
    assert!(error.message.contains("せん断"));
    assert_eq!(look(k, &w)["generation"], 3);
}

// Integrity: INV-013
#[test]
fn contact_follows_parent_and_releases_each_sliding_vertex() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let item = cube(k, "靴底");
    let op = json!({"op":"place","asset_id":item["asset_id"]});
    let placed = edit(k, &w, 1, json!([op, op])).unwrap();
    let (parent, foot) = (&placed["ids"][0], &placed["ids"][1]);
    let keys: Vec<_> = [0., 1., 2., 3., 4., 5., 6.]
        .into_iter()
        .enumerate()
        .map(|(i, x)| {
            let y = [1., 0.5, 0.5, 0.5, 2., 0.5, 0.][i];
            json!({"time":i as f32/30.,"location":[x,y,0.]})
        })
        .collect();
    edit(k, &w, 2, json!([{"op":"update","node_id":parent,"keyframes":keys},{"op":"update","node_id":foot,"parent":parent}])).unwrap();
    let check = |g, end, y| {
        call(
            k,
            "world_contact",
            json!({"project":"試作","world_id":w,"base_generation":g,"node_id":foot,"start":0.,"end":end,"fps":30,"plane_y_m":y}),
        )
    };
    let r = check(3, 7. / 30., 0.).unwrap();
    assert_eq!(r["revision_id"], item["revision_id"]);
    assert_eq!(r["frames"], 7);
    assert_eq!(r["contact_frames"], 4);
    assert_eq!(r["penetrating_frames"], 1);
    assert!((r["first_contact_s"].as_f64().unwrap() - 1. / 30.).abs() < 1e-6);
    assert!((r["drift_m"].as_f64().unwrap() - 2.).abs() < 1e-5);
    assert!((r["drift_at_s"].as_f64().unwrap() - 0.1).abs() < 1e-6);
    assert_eq!(r["min_gap_m"], -0.5);
    assert_eq!(r["max_gap_m"], 1.5);
    assert_eq!(check(2, 0.1, 0.).unwrap_err().code, "conflict");
    let single = check(3, 2. / 30., 0.).unwrap();
    assert_eq!(single["contact_frames"], 1);
    assert!(single.get("drift_m").unwrap().is_null());
    let airborne = check(3, 0.2, -1.).unwrap();
    assert!(airborne.get("first_contact_s").unwrap().is_null());
    assert_eq!(look(k, &w)["generation"], 3);
}

// Integrity: INV-013
#[test]
fn contact_ignores_unreferenced_positions_in_imported_glb() {
    use kai_core::geom::glb;
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let a = cube(k, "靴");
    let r = b.store.revision(a["revision_id"].as_str().unwrap()).unwrap();
    let mut model = (*k.model(&b.store, &r).unwrap()).clone();
    let mesh = &mut model.parts[0].mesh;
    mesh.positions.push([0., -3., 0.]);
    mesh.normals.push([0., 1., 0.]);
    for uv in [&mut mesh.uvs, &mut mesh.uvs1] {
        if !uv.is_empty() {
            uv.push([0., 0.]);
        }
    }
    let glb =
        glb::write(&[glb::ExportNode { name: "靴".into(), parent: None, transform: Default::default(), model: Some(&model) }]).unwrap();
    std::fs::write(b.store.root().join("imports/shoe.glb"), glb).unwrap();
    let item = call(k, "asset_import", json!({"project":"試作","path":"imports/shoe.glb","name":"靴の検査"})).unwrap();
    let r = b.store.revision(item["revision_id"].as_str().unwrap()).unwrap();
    assert!(k.model(&b.store, &r).unwrap().parts[0].mesh.positions.contains(&[0., -3., 0.]));
    let placed = edit(k, &w, 1, json!([{"op":"place","asset_id":item["asset_id"],"location":[0,3,0]}])).unwrap();
    for y in [0., 1.] {
        let v=call(k,"world_contact",json!({"project":"試作","world_id":w,"base_generation":2,"node_id":placed["ids"][0],"start":0.,"end":0.1,"fps":30,"plane_y_m":y})).unwrap();
        assert_eq!(v["contact_frames"], 0);
        assert_eq!(v["penetrating_frames"], 0);
        assert_eq!(v["min_gap_m"], 2.5 - y);
        assert!(v.get("drift_m").unwrap().is_null());
    }
}

#[path = "../../../../fixtures/screens/animated_plate.rs"]
mod clip_fixture;
use clip_fixture::animated_plate;

// Integrity: INV-013
#[test]
fn glb_clip_preview_apply_and_undo_pin_the_source() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let target = cube(k, "翼");
    let made = edit(k, &w, 1, json!([{"op":"place","asset_id":target["asset_id"],"location":[1,2,3]}])).unwrap();
    let id = &made["ids"][0];
    clip_fixture::prepare_import(b.store.root());
    let src = call(k, "asset_import", json!({"project":"試作","path":"imports/fold.glb","name":"翼の動き"})).unwrap();
    let rev = &src["revision_id"];
    let view = |p: Value| call(k, "world_clips", json!({"project":"試作","world_id":w,"revision_id":rev,"preview":p}));
    let mut plan =
        json!({"node_id":id,"revision_id":rev,"animation":0,"source_node":0,"axis_deg":[0,180,0],"seconds":3.,"start":1.,"repeats":2});
    let v = view(plan.clone()).unwrap();
    assert_eq!(v["generation"], 2);
    assert_eq!(v["tracks"][0]["target"], "関節");
    assert_eq!(v["tracks"][0]["rotation_closed"], true);
    assert_eq!(v["preview"]["after"], 5);
    assert_eq!(v["preview"]["keys"][1]["time"], 1.75);
    assert!((v["preview"]["keys"][1]["rotation_deg"][2].as_f64().unwrap() + 60.).abs() < 0.001);
    assert_eq!(v["preview"]["keys"][4]["location"], json!([1., 2., 3.]));
    let mut other = plan.clone();
    other["revision_id"] = target["revision_id"].clone();
    assert!(view(other).is_err());
    plan["op"] = json!("apply_clip");
    let mut bad = plan.clone();
    bad["source_node"] = json!(1);
    bad["overlay"] = json!(true);
    assert!(edit(k, &w, 2, json!([plan, bad])).is_err());
    assert_eq!(look(k, &w)["generation"], 2);
    edit(k, &w, 2, json!([plan])).unwrap();
    assert_eq!(k.world(&b.store, &w).unwrap().1.nodes[0].keyframes.len(), 5);
    assert!(edit(k, &w, 3, json!([plan])).is_err());
    k.step_world(&b.store, &w, Some(3), false).unwrap();
    assert!(k.world(&b.store, &w).unwrap().1.nodes[0].keyframes.is_empty());
    k.step_world(&b.store, &w, Some(4), true).unwrap();
    assert_eq!(k.world(&b.store, &w).unwrap().1.nodes[0].revision.as_deref(), target["revision_id"].as_str());
    assert_eq!(k.world(&b.store, &w).unwrap().1.nodes[0].keyframes.len(), 5);
}

// Integrity: INV-013
#[test]
fn glb_loop_preserves_direction_at_half_turns() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let mut bytes = animated_plate();
    let n = bytes.len();
    let rotations = [0_f32, 0., 0., 1., 0., 0., 1., 0.00000174533, 0., 0., 0.00000349066, -1.];
    for (chunk, q) in bytes[n - 48..].as_chunks_mut::<4>().0.iter_mut().zip(rotations) {
        chunk.copy_from_slice(&q.to_le_bytes());
    }
    std::fs::write(b.store.root().join("imports/turn.glb"), bytes).unwrap();
    let a = call(k, "asset_import", json!({"project":"試作","path":"imports/turn.glb","name":"車輪"})).unwrap();
    let made = edit(k, &w, 1, json!([{"op":"place","asset_id":a["asset_id"]}])).unwrap();
    edit(k,&w,2,json!([{"op":"apply_clip","node_id":made["ids"][0],"revision_id":a["revision_id"],"animation":0,"source_node":0,"seconds":4.,"repeats":2}])).unwrap();
    let state = k.world(&b.store, &w).unwrap().1;
    for (t, y) in [(0.5, 1.), (1.5, -1.), (2.5, 1.), (3.5, -1.)] {
        let q = kai_core::geom::sample(&state.nodes[0].keyframes, t).unwrap().quat();
        assert!(((q * glam::Vec3::X).y - y).abs() < 1e-5, "t={t}: {q:?}");
    }
}

// Integrity: INV-025
#[test]
fn slope_contact_tracks_tangent_motion_and_resets_on_penetration() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let a = cube(k, "支点");
    let placed = edit(k, &w, 1, json!([{"op":"place","asset_id":a["asset_id"]}])).unwrap();
    let node = &placed["ids"][0];
    // +X の端 (+1,−0.5,±2) が勾配 0.75 の面に接する。X を 0.4 m 進めば面上では 0.5 m。
    let keys: Vec<_> = [(0., 1.25), (0.4, 1.55), (0.4, 1.425), (0.9, 1.925), (0.9, 1.925)]
        .into_iter()
        .enumerate()
        .map(|(i, (x, y))| json!({"time":i as f32/30.,"location":[x,y,0.]}))
        .collect();
    edit(k, &w, 2, json!([{"op":"update","node_id":node,"keyframes":keys}])).unwrap();
    let ask = |g, sx, end| {
        call(
            k,
            "world_contact",
            json!({"project":"試作","world_id":w,"base_generation":g,"node_id":node,"plane_y_m":0.,"slope_x":sx,"start":0.,"end":end,"fps":30,"trace":true}),
        )
    };
    let r = ask(3, 0.75, 5. / 30.).unwrap();
    assert_eq!(r["contact_frames"], 4);
    assert_eq!(r["penetrating_frames"], 1);
    assert!((r["drift_m"].as_f64().unwrap() - 0.5).abs() < 1e-5);
    assert!((r["trace"][2]["gap_m"].as_f64().unwrap() + 0.1).abs() < 1e-5);
    for i in [0, 2, 3] {
        assert!(r["trace"][i]["drift_m"].is_null());
    }
    assert_eq!(r["trace"][4]["drift_m"], 0.);
    assert!(ask(3, 2.1, 1.).is_err());
    assert_eq!(ask(3, 0.75, 21.).unwrap_err().code, "limit_exceeded");
    let op = json!({"op":"bake_contact","node_id":node,"plane_y_m":0.,"slope_x":0.75,"start":0.,"end":5./30.,"fps":30,"preset":"sand","radius_m":0.2,"depth_m":0.,"particles":0,"pin":true,"seed":12});
    assert!(edit(k, &w, 3, json!([op, op])).is_err());
    edit(k, &w, 3, json!([op])).unwrap();
    let fixed = ask(4, 0.75, 5. / 30.).unwrap();
    assert_eq!(fixed["contact_frames"], 5);
    assert!(fixed["drift_m"].as_f64().unwrap() < 1e-5);
    assert_eq!(b.store.load().unwrap().project.format_version, 2);
    let usage = json!({"op":"set_usage","node_id":node,"role":"backdrop","partial":true,"baked_light":true});
    let weather = json!({"op":"set_weather","wind_m_s":[1,0,0],"temperature_c":-5,"snowfall":32,"seed":1,"gravity_m_s2":9.81});
    edit(k, &w, 4, json!([usage, weather])).unwrap();
    assert!(ask(5, 0.75, 0.1).is_err());
    assert_eq!(k.export_unreal(&b.store, &w, 4, None).unwrap_err().code, "conflict");
    assert_eq!(k.export_unreal(&b.store, &w, 5, None).unwrap_err().code, "unsupported");
    assert_eq!(look(k, &w)["usage"][node.as_str().unwrap()]["partial"], true);
}

// Integrity: INV-025
#[test]
fn pinning_keeps_the_approach_and_releases_above_the_plane() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let a = cube(k, "足");
    let placed=edit(k,&w,1,json!([{"op":"place","location":[0,0.5,0],"asset_id":a["asset_id"]},{"op":"set_terrain","terrain":{"size_m":10,"cells":64,"relief":{"kind":"flat"}}}])).unwrap();
    let node = placed["ids"][0].as_str().unwrap();
    let bake = json!({"op":"bake_contact","node_id":node,"plane_y_m":0.,"start":1.,"end":2.,"fps":30,"preset":"snow","radius_m":0.4,"depth_m":0.03,"particles":8,"pin":true,"seed":3});
    edit(k, &w, 2, json!([bake])).unwrap();
    let original = k.world(&b.store, &w).unwrap().1;
    let pose = |s: &kai_core::world::WorldState, t| kai_core::geom::sample(&s.nodes[0].keyframes, t).unwrap().translation;
    assert_eq!(pose(&original, 0.5), [0., 0.5, 0.]);
    assert!((pose(&original, 1.)[1] - 0.47).abs() < 1e-6);
    assert_eq!(original.impacts[0].event.speed_m_s, 0.);
    // 同じ跡を粗い地形の格子間に置いた場合、指定深さを実際の深さとして報告しない。
    let mut coarse = original.clone();
    let land = coarse.terrain.as_mut().unwrap();
    land.cells = 16;
    land.focus = 1.;
    coarse.impacts[0].event.point_m = [0.05, 0., 0.];
    coarse.impacts[0].event.radius_m = 0.085;
    assert!(coarse.mark_warning().unwrap().contains("29.96 mm"));
    assert!(edit(k, &w, 3, json!([{"op":"clear_terrain"}])).is_err());
    assert_eq!(k.world(&b.store, &w).unwrap().1, original);
    k.step_world(&b.store, &w, Some(3), false).unwrap();
    let times = [1., 1. + 1. / 30., 1. + 2. / 30.];
    edit(
        k,
        &w,
        4,
        json!([{"op":"update","node_id":node,"keyframes":[
            {"time":times[0],"location":[0,0.5,0]},
            {"time":times[1],"location":[0.3,0.5,0]},
            {"time":times[2],"location":[0.3,0.502,0]}
        ]}]),
    )
    .unwrap();
    edit(k, &w, 5, json!([bake])).unwrap();
    let pinned = k.world(&b.store, &w).unwrap().1;
    assert!(pose(&pinned, times[1])[0].abs() < 1e-6);
    assert!(pose(&pinned, times[2])[1] > 0.5019);
    assert_eq!(pose(&pinned, 1.3), [0.3, 0.502, 0.]);
}

// Integrity: INV-025
#[test]
fn simulated_body_bakes_the_first_hit_and_rejects_replacing_keys() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let a = cube(k, "落下");
    let placed = edit(
        k,
        &w,
        1,
        json!([
            {"op":"set_terrain","terrain":{"size_m":10,"cells":32,"relief":{"kind":"flat"}}},
            {"op":"place","asset_id":a["asset_id"],"location":[0,1.5,0]},
            {"op":"set_weather","gravity_m_s2":10,"temperature_c":-1,"wind_m_s":[0,0,0],"snowfall":0,"seed":6}
        ]),
    )
    .unwrap();
    let node = placed["ids"][1].as_str().unwrap();
    let op = json!({"op":"simulate_body","node_id":node,"seconds":1,"velocity_m_s":[0,0,0],"mass_kg":2,"drag_kg_s":0,"friction":0.2,"restitution":0.5,"preset":"soil","particles":16,"seed":456});
    let mut out = op.clone();
    out["velocity_m_s"] = json!([80, 0, 0]);
    assert!(edit(k, &w, 2, json!([out])).is_err());
    edit(k, &w, 2, json!([op])).unwrap();
    let view = look(k, &w);
    let measured = call(
        k,
        "world_contact",
        json!({"project":"試作","world_id":w,"base_generation":3,"node_id":node,"plane_y_m":0.,"start":0.,"end":1.,"fps":30,"trace":true}),
    )
    .unwrap();
    assert!(measured["trace"].as_array().unwrap().iter().all(|f| f.get("surface_gap_y_m").is_none()));
    let record = &view["bodies"][node];
    assert_eq!(record["half_width_m"], 5.);
    assert_eq!(record["support_m"][1], 1.);
    assert_eq!(record["normal"][1], 1.);
    let t = record["first_hit_s"].as_f64().unwrap();
    assert!((t - 0.2_f64.sqrt()).abs() < 1e-6);
    assert!((record["impulse_ns"].as_f64().unwrap() - 3. * 20_f64.sqrt()).abs() < 1e-5);
    assert_eq!(view["impacts"][0]["event"]["time_s"], t);
    let state = k.world(&b.store, &w).unwrap().1;
    assert!(edit(k, &w, 3, json!([op])).is_err());
    assert_eq!(k.world(&b.store, &w).unwrap().1, state);
    let count = |at| {
        k.frame(&b.store, &state, Some(at)).unwrap().batches.into_iter().filter(|b| b.is_particle()).map(|b| b.worlds.len()).sum::<usize>()
    };
    assert_eq!(count(t as f32 - 0.01), 0);
    assert_eq!(count(t as f32), 16);
    k.step_world(&b.store, &w, Some(3), false).unwrap();
    let before = k.world(&b.store, &w).unwrap().1;
    assert!(before.impacts.is_empty() && before.bodies.is_empty() && before.nodes[0].keyframes.is_empty());
    k.step_world(&b.store, &w, Some(4), true).unwrap();
    assert_eq!(k.world(&b.store, &w).unwrap().1, state);
}

// Integrity: INV-025
#[test]
fn contact_rechecks_the_pinned_display_even_after_preview() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    clip_fixture::prepare_import(b.store.root());
    let src = call(k, "asset_import", json!({"project":"試作","path":"imports/fold.glb","name":"板"})).unwrap();
    let rev = b.store.revision(src["revision_id"].as_str().unwrap()).unwrap();
    let placed = edit(
        k,
        &w,
        1,
        json!([
            {"op":"place","asset_id":src["asset_id"]},
            {"op":"set_terrain","terrain":{"size_m":10,"cells":32,"relief":{"kind":"flat"}}}
        ]),
    )
    .unwrap();
    let node = &placed["ids"][0];
    let measure = || {
        call(
            k,
            "world_contact",
            json!({"project":"試作","world_id":w,"base_generation":2,"node_id":node,
        "start":0.,"end":0.1,"fps":30,"plane_y_m":0.}),
        )
    };
    k.model(&b.store, &rev).unwrap();
    assert_eq!(measure().unwrap()["contact_frames"], 3);
    let file = b.store.revision_file(&rev, kai_core::model::FileRole::Display).unwrap();
    let mut bytes = std::fs::read(&file).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(file, bytes).unwrap();
    let header = b.store.root().join("project.json");
    let before = std::fs::read(&header).unwrap();
    let bake = json!({"op":"bake_contact","node_id":node,"plane_y_m":0.,"start":0.,"end":0.1,"fps":30,
        "preset":"snow","radius_m":0.4,"depth_m":0.03,"particles":8,"pin":true,"seed":3});
    let body = json!({"op":"simulate_body","node_id":node,"seconds":1,"velocity_m_s":[0,0,0],"mass_kg":2,
        "drag_kg_s":0,"friction":0.2,"restitution":0.5,"preset":"soil","particles":16,"seed":456});
    for op in [bake, body] {
        assert_eq!(edit(k, &w, 2, json!([op])).unwrap_err().code, "corrupt");
        assert_eq!(std::fs::read(&header).unwrap(), before);
    }
    assert_eq!(measure().unwrap_err().code, "corrupt");
}

// Integrity: INV-022, INV-025
#[test]
fn recovered_conditions_are_reported_and_cannot_start_a_new_movie() {
    for header in [false, true] {
        let b = bench();
        let kai = b.kai.clone().with_renderer(Arc::new(Recorder::default()));
        let w = new_world(&kai);
        edit(&kai, &w, 1, json!([{"op":"set_camera","name":"峠","location":[1,3,8]}])).unwrap();
        let weather = json!({"op":"set_weather","gravity_m_s2":10,"temperature_c":-1,"wind_m_s":[1,0,0],"snowfall":24,"seed":6});
        edit(&kai, &w, 2, json!([weather])).unwrap();
        let (at, _, _) = kai.world(&b.store, &w).unwrap();
        let path = if header { "project.json".to_string() } else { format!("worlds/{w}/{:06}.json", at.head.seq) };
        std::fs::write(b.store.root().join(path), b"{").unwrap();
        let view = look(&kai, &w);
        assert!(!view["warnings"].as_array().unwrap().is_empty());
        assert!(view.get("weather").is_none());
        assert_eq!(edit(&kai, &w, view["generation"].as_u64().unwrap(), json!([weather])).unwrap_err().code, "corrupt");
        let p = json!({"project":"試作","world_id":w,"width":64,"height":64,"fps":24,"end":1});
        assert_eq!(call(&kai, "world_movie", p).unwrap_err().code, "corrupt");
        assert!(b.store.jobs().unwrap().is_empty());
    }
}

// Integrity: INV-025
#[test]
fn unreal_sample_requires_every_grain_and_the_deformed_vertex() {
    let b = bench();
    let k = &b.kai;
    let w = new_world(k);
    let a = cube(k, "雪上");
    let placed = edit(
        k,
        &w,
        1,
        json!([
            {"op":"place","location":[0,0.5,0],"asset_id":a["asset_id"]},
            {"op":"set_terrain","terrain":{"size_m":10,"cells":64,"relief":{"kind":"flat"}}},
            {"op":"set_weather","gravity_m_s2":9.81,"temperature_c":-5,"wind_m_s":[1,0,0],"snowfall":8,"seed":47}
        ]),
    )
    .unwrap();
    let node = &placed["ids"][0];
    edit(
        k,
        &w,
        2,
        json!([{"op":"bake_contact","node_id":node,"plane_y_m":0.,"start":1.,"end":2.,"fps":30,
      "preset":"snow","radius_m":0.4,"depth_m":0.03,"particles":8,"pin":true,"seed":3}]),
    )
    .unwrap();
    let export = |time: f32| {
        let r = call(k, "world_unreal_export", json!({"project":"試作","world_id":w,"base_generation":3,"time":time})).unwrap();
        let path = b.store.path(r["path"].as_str().unwrap()).unwrap();
        let m: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        (r, m, path.with_file_name("result.json"))
    };
    let shot = kai_core::unreal::Shot { camera_id: "test".into(), start: 0., end: 2., fps: 24 };
    assert_eq!(k.export_shot(&b.store, &w, 3, None, Some(&shot)).unwrap_err().code, "unsupported");
    assert_eq!(k.export_unreal(&b.store, &w, 3, None).unwrap_err().code, "unsupported");
    let (_, before, _) = export(0.);
    assert_eq!(before["effects"]["marks"], 0);
    assert!(before["effects"]["probe"].is_null());
    let (r, m, path) = export(1.);
    assert_eq!(m["format"], "kai.unreal.v2");
    let fx = &m["effects"];
    assert_eq!(fx["grains"], 8);
    assert_eq!(fx["marks"], 1);
    assert_eq!(fx["weather"]["seed"], 47);
    assert_eq!(fx["impacts"][0]["event"]["seed"], 3);
    let probe = &fx["probe"]["after_cm"];
    assert!(probe[2].as_f64().unwrap() < -1.);
    assert_ne!(before["glb_sha256"], m["glb_sha256"]);
    assert_eq!(export(1.).1["glb_sha256"], m["glb_sha256"]);
    let rows: Vec<_> = m["actors"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, a)| {
            json!({
                "index":i,"label":a["label"],"origin_cm":a["origin_cm"],"size_cm":a["size_cm"]
            })
        })
        .collect();
    let mut report = json!({"format":"kai.unreal.result.v2","transfer_id":r["transfer_id"],
        "glb_sha256":r["sha256"],"actors":rows,"probe_cm":probe});
    let inspect = |v: &Value| {
        std::fs::write(&path, v.to_string()).unwrap();
        k.inspect_unreal(&b.store, &w, r["transfer_id"].as_str().unwrap())
    };
    assert_eq!(inspect(&report).unwrap_err().code, "incomplete");
    report["preview_cut"] = json!(false);
    assert_eq!(inspect(&report).unwrap()["unmatched"], 0);
    report["probe_cm"] = fx["probe"]["before_cm"].clone();
    assert_eq!(inspect(&report).unwrap_err().code, "incomplete");
    report["probe_cm"] = probe.clone();
    let last = rows.len() - 1;
    assert_eq!(m["actors"][last]["owner"], "@grain");
    report["actors"][last]["origin_cm"][0] = json!(999.);
    assert_eq!(inspect(&report).unwrap_err().code, "incomplete");
    report["actors"].as_array_mut().unwrap().pop();
    assert_eq!(inspect(&report).unwrap_err().code, "incomplete");
    edit(k, &w, 3, json!([{"op":"clear_impacts"}])).unwrap();
    edit(
        k,
        &w,
        4,
        json!([{"op":"bake_contact","node_id":node,"plane_y_m":0.,"start":1.,"end":2.,"fps":30,
      "preset":"snow","radius_m":0.4,"depth_m":0.00005,"particles":0,"pin":true,"seed":3}]),
    )
    .unwrap();
    let tiny = k.export_unreal(&b.store, &w, 5, Some(1.)).unwrap();
    let file = b.store.path(tiny["path"].as_str().unwrap()).unwrap();
    let tm: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let mut small = json!({"format":"kai.unreal.result.v2","transfer_id":tiny["transfer_id"],"glb_sha256":tiny["sha256"],
      "preview_cut":false,"actors":rows,"probe_cm":tm["effects"]["probe"]["before_cm"]});
    let measure = |v: &Value| {
        std::fs::write(file.with_file_name("result.json"), v.to_string()).unwrap();
        k.inspect_unreal(&b.store, &w, tiny["transfer_id"].as_str().unwrap())
    };
    assert_eq!(measure(&small).unwrap_err().code, "incomplete");
    small["probe_cm"] = tm["effects"]["probe"]["after_cm"].clone();
    assert_eq!(measure(&small).unwrap()["probe_error_cm"], 0.);
}

// Integrity: INV-013
#[test]
fn unreal_never_loses_a_visible_model_with_half_a_reference() {
    for missing_asset in [false, true] {
        let b = bench();
        let k = &b.kai;
        let w = new_world(k);
        let a = cube(k, "足場");
        edit(k, &w, 1, json!([{"op":"place","asset_id":a["asset_id"]},{"op":"place","asset_id":a["asset_id"]}])).unwrap();
        let mut state = k.world(&b.store, &w).unwrap().1;
        if missing_asset {
            state.nodes[0].asset = None;
        } else {
            state.nodes[0].revision = None;
        }
        let at = b.store.begin().unwrap().commit_world(&Default::default(), &w, state, &()).unwrap();
        assert_eq!(k.export_unreal(&b.store, &w, at.generation, Some(0.)).unwrap_err().code, "corrupt");
    }
}
