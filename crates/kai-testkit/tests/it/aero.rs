use crate::{Bench, bench};
use kai_core::aero::{FlowRun, FlowSolver, FlowWindow};
use kai_core::geom::flow::Domain;
use kai_core::geom::{Material, Primitive, Transform};
use kai_core::model::Recipe;
use kai_core::service::{About, JobOptions};
use kai_core::{Edit, KaiError, Result, tools};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

/// 決まった値を返す計算。面で測った抵抗と、ばらつきを選べる。
struct Fake {
    surface: f64,
    swing: f64,
}
impl FlowSolver for Fake {
    fn solve(&self, d: &Domain, _: f32, progress: &mut dyn FnMut(f32), stop: &dyn Fn() -> bool) -> Result<FlowRun> {
        progress(0.5);
        if self.surface == 0.0 {
            // 止められるまで解き続ける
            while !stop() {
                std::thread::sleep(Duration::from_millis(5));
            }
            return Err(KaiError::new("cancelled", "中止しました"));
        }
        assert!(d.half && d.frontal_area > 0.0);
        let windows = [-1.0, 1.0].map(|s| FlowWindow { drag: 1.0 + s * self.swing, lift: -0.5, pitch: -0.7, leak: 0.0 }).to_vec();
        Ok(FlowRun { steps: 10, windows, surface_drag: self.surface, device: "fake".into(), png: b"\x89PNG fake".to_vec() })
    }
}

fn setup(f: Fake) -> (Bench, Value) {
    let mut b = bench();
    b.kai = b.kai.with_flow(Arc::new(f));
    let recipe = Recipe { primitive: Primitive::Box { size: [2.0, 1.0, 1.0] }, material: Material::default() };
    let c = b.kai.create_primitive(&b.store, &Edit::default(), "箱", recipe, Transform::default(), About::default()).unwrap();
    let ask = json!({"project": "試作", "revision_id": c.revision_id, "front": "+x", "cells": 24, "wait_seconds": 20});
    (b, ask)
}
fn call(b: &Bench, v: Value) -> Result<Value> {
    tools::call(&b.kai, "aero_analyze", v).map(|o| o.value)
}

// Integrity: INV-008
#[test]
fn an_airflow_result_is_never_called_verified() {
    let checked = |surface, swing| {
        let (b, ask) = setup(Fake { surface, swing });
        let before = b.store.load().unwrap();
        let j = call(&b, ask).unwrap();
        assert_eq!(j["status"], "succeeded", "{j}");
        // 作品もリビジョンも変えない
        assert_eq!(b.store.load().unwrap().state, before.state);
        assert!(b.store.root().join(j["result"]["path"].as_str().unwrap()).is_file());
        j["result"].clone()
    };
    let failed = |r: &Value| -> Vec<String> {
        r["checks"].as_array().unwrap().iter().filter(|c| c["status"] == "fail").map(|c| c["id"].as_str().unwrap().into()).collect()
    };
    let good = checked(1.01, 0.05);
    assert_eq!(good["verification"], "unverified");
    assert!((good["drag_area_m2"].as_f64().unwrap() - 1.0).abs() < 1e-9 && failed(&good).is_empty(), "{good}");
    assert!((good["variation"]["drag_area_m2"].as_f64().unwrap() - 0.05).abs() < 1e-9);
    assert!(good.get("front_lift_area_m2").is_none(), "車輪が無ければ前後に分けない");
    let bad = checked(1.1, 0.3);
    assert_eq!((bad["verification"].as_str().unwrap(), failed(&bad)), ("fail", vec!["aero.two_ways".into(), "aero.settled".into()]));
}

#[test]
fn airflow_requests_are_checked_before_starting_and_can_be_cancelled() {
    let (b, ask) = setup(Fake { surface: 0.0, swing: 0.0 });
    let with = |k: &str, v: Value| {
        let mut a = ask.clone();
        a[k] = v;
        call(&b, a).unwrap_err().code
    };
    assert_eq!(with("cells", json!(4)), "invalid_argument");
    assert_eq!(with("front", json!("+y")), "invalid_argument");
    assert_eq!(with("wheels", json!([{"parts": ["タイヤ"]}])), "invalid_argument");
    assert_eq!(with("speed_formula", json!("v*2")), "invalid_argument");
    assert_eq!(with("revision_id", json!("rev_00000000000000000000000000000000")), "not_found");
    assert!(b.store.jobs().unwrap().is_empty());
    let mut quick = ask.clone();
    quick["wait_seconds"] = json!(0);
    let j = call(&b, quick).unwrap();
    let id = j["id"].as_str().unwrap();
    b.store.request_cancel(id).unwrap();
    assert_eq!(b.kai.wait_job(&b.store, id, Duration::from_secs(10)).unwrap().status, kai_core::job::JobStatus::Cancelled);
    // 気流を解けない起動方法では、そう断る
    let plain = bench();
    let p = serde_json::from_value(json!({"revision_id": "x", "front": "+x"})).unwrap();
    assert_eq!(plain.kai.analyze_aero(&plain.store, p, JobOptions::default()).unwrap_err().code, "unsupported");
    assert_eq!(plain.kai.engines()[0]["capabilities"]["aero_comparison"], false);
}
