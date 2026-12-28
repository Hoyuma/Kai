use crate::{Bench, bench};
use kai_core::geom::CheckStatus;
use kai_core::job::JobStatus;
use kai_core::{solidcraft, tools};
use serde_json::{Value, json};

/// 前後を絞った、左右対称の胴。
fn hull() -> Value {
    let half = |x: f32, s: f32| json!([[x, s, 0.0], [x, s * 0.7, s * 0.8], [x, -s * 0.6, s], [x, -s, 0.0]]);
    json!({"sections": [half(-2.0, 0.3), half(-1.0, 0.6), half(1.0, 0.5), half(2.0, 0.2)], "mirror": "z", "creases": [{"point": 1, "strength": 0.5}]})
}
fn part(name: &str, more: Value) -> Value {
    let mut p = json!({"name": name, "shape": "loft", "loft": hull()});
    more.as_object().unwrap().iter().for_each(|(k, v)| p[k] = v.clone());
    p
}
fn call(b: &Bench, tool: &str, parts: Value) -> kai_core::Result<Value> {
    tools::call(&b.kai, tool, json!({"project": "試作", "name": "車", "parts": parts, "wait_seconds": 20})).map(|o| o.value)
}

// Integrity: INV-005, INV-008
#[test]
fn a_loft_is_checked_against_the_size_kai_calculated() {
    let b = bench();
    let j = call(&b, "blender_generate", json!([part("車体", json!({"location": [1, 2, 3], "rotation_deg": [0, 90, 0]}))])).unwrap();
    assert_eq!((&j["status"], &j["result"]["verification"]), (&json!("succeeded"), &json!("pass")), "{j}");
    // 横を向けたので、長さは Z に出る
    assert!((j["result"]["measurement"]["size"][2].as_f64().unwrap() - 4.0).abs() < 1e-4, "{j}");
    let ids = |j: &Value| -> Vec<String> {
        let c = j["result"]["checks"].as_array().unwrap();
        c.iter().filter(|c| c["status"] == "fail").map(|c| c["id"].as_str().unwrap().into()).collect()
    };
    for (name, id) in [("unturned", "request.part"), ("torn", "loft.closed")] {
        let j = call(&b, "blender_generate", json!([part(name, json!({"rotation_deg": [0, 90, 0]}))])).unwrap();
        assert!(ids(&j).contains(&id.to_string()), "{name}: {j}");
    }
}

#[test]
fn job_answers_leave_out_the_points_but_the_revision_keeps_them() {
    let b = bench();
    let j = call(&b, "blender_generate", json!([part("車体", json!({}))])).unwrap();
    assert!(j["params"]["parts"][0]["loft"]["sections"].as_str().unwrap().contains("断面 4 個 × 4 点"), "{}", j["params"]);
    let rev = b.store.revision(j["result"]["revision_id"].as_str().unwrap()).unwrap();
    let kept = &rev.provenance.params["parts"][0];
    assert_eq!(kept["loft"]["sections"].as_array().unwrap().len(), 4);
    // 読んだ指定を、そのまま送り直して作り直せる
    let again = call(&b, "blender_generate", json!([kept])).unwrap();
    assert_eq!(again["result"]["measurement"], j["result"]["measurement"]);
}

// Integrity: INV-011
#[test]
fn loft_requests_that_cannot_be_met_are_refused_before_starting() {
    let b = bench();
    let cut = |c: Value| json!([{"name": "箱", "shape": "box", "size": [1, 1, 1], "cuts": [c]}]);
    for (parts, code) in [
        (json!([part("a", json!({"size": [1, 1, 1]}))]), "invalid_argument"),
        (json!([part("a", json!({"bevel": {"width": 0.01}}))]), "unsupported"),
        (json!([part("a", json!({"shape": "box", "size": [1, 1, 1]}))]), "invalid_argument"),
        (json!([{"name": "a", "shape": "loft"}]), "invalid_argument"),
        (json!([{"name": "a", "shape": "box"}]), "invalid_argument"),
        (json!([{"name": "a", "shape": "loft", "loft": {"sections": hull()["sections"], "expression": "x*2"}}]), "invalid_argument"),
        (cut(json!({"shape": "loft"})), "invalid_argument"),
        (cut(json!({"shape": "loft", "loft": {"sections": [[[0, 0, 0], [1, 0, 0], [1, 1, 0]]]}})), "invalid_argument"),
    ] {
        assert_eq!(call(&b, "blender_generate", parts.clone()).unwrap_err().code, code, "{parts}");
    }
    let mut big = hull();
    big["steps"] = json!([16, 16]);
    big["repeat"] = json!({"axis": "x", "count": 64});
    assert_eq!(call(&b, "blender_generate", json!([part("a", json!({"loft": big}))])).unwrap_err().code, "limit_exceeded");
    // SolidCraft は、近い形に置き換えずに断る
    for parts in [json!([part("a", json!({}))]), cut(json!({"shape": "loft", "loft": hull()}))] {
        assert_eq!(call(&b, "solidcraft_generate", parts).unwrap_err().code, "unsupported");
    }
    assert!(b.store.jobs().unwrap().is_empty());
    assert!(!solidcraft::capabilities().to_string().contains("loft"));
}

#[test]
fn parts_without_a_loft_are_stored_as_before() {
    // 以前の版が残した依頼と同じ内容なら、再送が二重にならない
    let b = bench();
    let job = call(&b, "blender_generate", json!([{"name": "箱", "shape": "box", "size": [1, 1, 1]}])).unwrap();
    let p = b.store.job(job["id"].as_str().unwrap()).unwrap();
    assert_eq!((p.status, p.params["parts"][0].get("loft")), (JobStatus::Succeeded, None));
    assert_eq!(b.store.revision(p.result.unwrap()["revision_id"].as_str().unwrap()).unwrap().status, CheckStatus::Pass);
}
