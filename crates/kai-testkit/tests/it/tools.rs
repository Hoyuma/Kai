use crate::bench;
use kai_core::tools;
use serde_json::{Value, json};

// Integrity: INV-009
#[test]
fn tools_and_direct_calls_see_the_same_state() {
    let b = bench();
    let call = |n: &str, v: Value| tools::call(&b.kai, n, v).unwrap().value;
    let made = call(
        "mesh_create_primitive",
        json!({"project": "試作", "name": "台", "primitive": {"shape": "box", "size": [4.2, 1.4, 1.8]}, "location": [0, 0.7, 0], "request_id": "a"}),
    );
    assert_eq!(made["checks"].as_array().unwrap().iter().filter(|c| c["status"] != "pass").count(), 0);
    assert_eq!(call("scene_inspect", json!({"project": "試作"})), b.kai.inspect_scene(&b.store).unwrap());
    let g = made["generation"].clone();
    let moved =
        call("node_update", json!({"project": "試作", "node_id": made["node_id"], "base_generation": g, "rotation_deg": [0, 90, 0]}));
    let size = &moved["scene"]["nodes"][0]["world_size"];
    assert!((size[0].as_f64().unwrap() - 1.8).abs() < 1e-5 && (size[2].as_f64().unwrap() - 4.2).abs() < 1e-5, "{size}");
    // 位置は指定していないので変わらない
    assert!((moved["scene"]["nodes"][0]["location"][1].as_f64().unwrap() - 0.7).abs() < 1e-6);
    let e =
        tools::call(&b.kai, "node_update", json!({"project": "試作", "node_id": made["node_id"], "base_generation": g, "visible": false}))
            .err()
            .unwrap();
    assert_eq!(e.code, "conflict");
}

// Integrity: INV-006
#[test]
fn tools_reject_unknown_fields_and_outside_paths() {
    let b = bench();
    for (n, v) in [
        ("scene_inspect", json!({"project": "../試作"})),
        ("scene_inspect", json!({"project": "試作", "path": "C:/"})),
        ("asset_import", json!({"project": "試作", "path": "../../x.glb"})),
        ("asset_export", json!({"project": "試作", "file": "../x.glb"})),
        ("revision_inspect", json!({"project": "試作", "revision_id": "../../x"})),
        ("job_status", json!({"project": "試作", "job_id": "..\\..\\x"})),
        ("blender_generate", json!({"project": "試作", "name": "x", "parts": [], "python": "import os"})),
        ("node_update", json!({"project": "試作", "node_id": "x"})),
        ("run_python", json!({})),
    ] {
        assert!(tools::call(&b.kai, n, v.clone()).is_err(), "{n} {v}");
    }
}

// Integrity: INV-011
#[test]
fn no_tool_accepts_code_or_commands() {
    for t in tools::all() {
        assert!(t.name.len() <= 64 && t.name.bytes().all(|c| c.is_ascii_lowercase() || c == b'_'), "{}", t.name);
        assert_eq!((&t.schema["type"], &t.schema["additionalProperties"]), (&json!("object"), &json!(false)), "{}", t.name);
        let props = t.schema["properties"].as_object().unwrap();
        for bad in ["code", "script", "python", "command", "shell", "args", "exe", "env", "url"] {
            assert!(!props.contains_key(bad), "{}: {bad}", t.name);
        }
        for r in t.schema["required"].as_array().unwrap() {
            assert!(props.contains_key(r.as_str().unwrap()), "{}", t.name);
        }
    }
}
