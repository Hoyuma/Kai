use crate::{Bench, bench};
use kai_core::KaiError;
use kai_core::geom::CheckStatus;
use kai_core::job::{Job, JobStatus};
use kai_core::model::FileRole;
use kai_core::service::{GenerateParams, JobOptions};
use kai_core::solidcraft::{COMMANDS, plan};
use serde_json::{Value, json};
use std::time::Duration;

fn params(part: Value) -> GenerateParams {
    serde_json::from_value(json!({"name": "部品", "parts": [part]})).unwrap()
}
fn cube(name: &str) -> Value {
    json!({"name": name, "shape": "box", "size": [0.08, 0.01, 0.05], "location": [0.1, 0.2, 0.3]})
}
fn run(b: &Bench, name: &str) -> Job {
    let j = b.kai.generate_solid(&b.store, params(cube(name)), JobOptions::default()).unwrap();
    let j = b.kai.wait_job(&b.store, &j.id, Duration::from_secs(20)).unwrap();
    assert!(j.status.is_done(), "{j:?}");
    j
}

// Integrity: INV-005, INV-008
#[test]
fn solids_keep_the_original_the_step_and_exact_values() {
    let b = bench();
    let j = run(&b, "板");
    assert_eq!(j.status, JobStatus::Succeeded, "{j:?}");
    let r = b.store.revision(j.result.as_ref().unwrap()["revision_id"].as_str().unwrap()).unwrap();
    assert_eq!((r.status, r.provenance.engine.as_str()), (CheckStatus::Pass, "solidcraft"), "{:?}", r.checks);
    for role in [FileRole::Source, FileRole::Solid, FileRole::Display] {
        assert!(b.store.revision_file(&r, role).is_ok());
    }
    let s = r.solid.unwrap();
    assert!((s.volume - 0.08 * 0.01 * 0.05).abs() < 1e-12 && (s.size[1] - 0.01).abs() < 1e-12, "{s:?}");
}

// Integrity: INV-008
#[test]
fn a_solid_that_differs_from_the_request_or_the_mesh_fails_verification() {
    let b = bench();
    for (name, id) in [("bad-solid", "solid.volume"), ("misplaced", "request.part"), ("mesh-at-origin", "solid.bounds")] {
        let r = run(&b, name).result.unwrap();
        assert_eq!(r["verification"], "fail", "{name}");
        assert!(r["checks"].as_array().unwrap().iter().any(|c| c["id"] == id && c["status"] == "fail"), "{name}: {}", r["checks"]);
    }
}

// Integrity: INV-008
#[test]
fn a_solid_with_the_wrong_orientation_fails_verification() {
    let b = bench();
    // 偽の CAD は回転を無視する。寸法・重心・体積・メッシュとの一致は、すべて正しく見える
    let mut part = cube("板");
    part["rotation_deg"] = json!([0, 90, 0]);
    let j = b.kai.generate_solid(&b.store, params(part), JobOptions::default()).unwrap();
    let r = b.kai.wait_job(&b.store, &j.id, Duration::from_secs(20)).unwrap().result.unwrap();
    let failed: Vec<&str> =
        r["checks"].as_array().unwrap().iter().filter(|c| c["status"] != "pass").map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(failed, ["request.part"], "{}", r["checks"]);
}

// Integrity: INV-007
#[test]
fn a_missing_or_failing_cad_leaves_the_project_usable() {
    let mut b = bench();
    let before = b.store.load().unwrap();
    let j = run(&b, "error");
    assert_eq!(j.status, JobStatus::Failed);
    assert!(j.error.unwrap().message.contains("半径が大きすぎます"));
    assert_eq!(b.store.load().unwrap().state, before.state);
    b.kai = b.kai.with_solidcraft(Err(KaiError::new("disabled", "SolidCraft がありません")));
    let e = b.kai.generate_solid(&b.store, params(cube("板")), JobOptions::default()).unwrap_err();
    assert_eq!(e.code, "disabled");
    assert_eq!(b.kai.engines()[2]["status"], "unavailable");
}

// Integrity: INV-011
#[test]
fn only_known_commands_are_sent_and_impossible_parts_are_refused() {
    let all = json!([
        {"name": "a", "shape": "box", "size": [1, 1, 1], "bevel": {"width": 0.1}, "rotation_deg": [10, 20, 30],
         "cuts": [{"shape": "cylinder", "size": [0.2, 2, 0.2], "rotation_deg": [90, 0, 0]}, {"shape": "cone", "size": [0.2, 0.2, 0.2]}]},
        {"name": "file.export", "shape": "sphere", "size": [1, 1, 1]},
        {"name": "c", "shape": "torus", "size": [1, 0.2, 1]}
    ]);
    let p: GenerateParams = serde_json::from_value(json!({"name": "x", "parts": all})).unwrap();
    let script = plan(&p.parts).unwrap().script;
    let used: Vec<&str> = script.as_array().unwrap().iter().map(|s| s["command"].as_str().unwrap()).collect();
    assert!(used.len() > 12 && used.iter().all(|c| COMMANDS.contains(c)), "{used:?}");
    // ファイル・プラグイン・式を扱うコマンドは、一覧そのものに無い
    assert!(COMMANDS.iter().all(|c| ["solid.", "inspect.", "appearance."].iter().any(|k| c.starts_with(k))));
    for (part, code) in [
        (json!({"name": "だ円", "shape": "cylinder", "size": [1, 1, 2]}), "unsupported"),
        (json!({"name": "球", "shape": "sphere", "size": [1, 1, 1], "bevel": {"width": 0.1}}), "unsupported"),
        (json!({"name": "丸めすぎ", "shape": "box", "size": [1, 0.1, 1], "bevel": {"width": 0.05}}), "invalid_argument"),
        (json!({"name": "*", "shape": "box", "size": [1, 1, 1]}), "invalid_argument"),
    ] {
        assert_eq!(plan(&params(part.clone()).parts).err().unwrap().code, code, "{part}");
    }
}

// Integrity: INV-004
#[test]
fn the_same_request_id_on_another_engine_is_another_job() {
    let b = bench();
    let opt = || JobOptions { request_id: Some("r".into()), retry_of: None };
    let a = b.kai.generate(&b.store, params(cube("板")), opt()).unwrap();
    let c = b.kai.generate_solid(&b.store, params(cube("板")), opt()).unwrap();
    assert_ne!(a.id, c.id);
    assert_eq!(b.kai.generate_solid(&b.store, params(cube("板")), opt()).unwrap().id, c.id);
    b.kai.shutdown();
}
