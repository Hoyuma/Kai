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

// Integrity: INV-004
#[test]
fn a_resent_request_gets_its_first_answer_even_after_the_target_is_gone() {
    let b = bench();
    let call = |n: &str, v: Value| tools::call(&b.kai, n, v).map(|o| o.value);
    let wait = |j: Value| call("job_status", json!({"project": "試作", "job_id": j["id"], "wait_seconds": 20})).unwrap();
    let made =
        call("mesh_create_primitive", json!({"project": "試作", "name": "台", "primitive": {"shape": "box", "size": [1, 1, 1]}})).unwrap();
    let update =
        json!({"project": "試作", "node_id": made["node_id"], "base_generation": made["generation"], "visible": false, "request_id": "u"});
    let revise = json!({"project": "試作", "asset_id": made["asset_id"], "base_generation": 3, "primitive": {"shape": "box", "size": [2, 1, 1]}, "request_id": "v"});
    let first = call("node_update", update.clone()).unwrap()["generation"].clone();
    let second = call("mesh_revise_primitive", revise.clone()).unwrap()["revision_id"].clone();
    let part = json!([{"name": "車体", "shape": "box", "size": [1, 1, 1]}]);
    let generate = json!({"project": "試作", "asset_id": made["asset_id"], "parts": part, "request_id": "g"});
    let job = wait(call("blender_generate", generate.clone()).unwrap());
    assert_eq!(job["status"], "succeeded", "{job}");
    let mut solid = generate.clone();
    solid["request_id"] = json!("s");
    let cad = wait(call("solidcraft_generate", solid.clone()).unwrap());
    // 作る前まで取り消して、ノードもモデルもシーンから無くす
    while b.kai.undo(&b.store, None).is_ok() {}
    assert!(b.store.load().unwrap().state.assets.is_empty());
    assert_eq!(call("node_update", update).unwrap()["generation"], first);
    assert_eq!(call("mesh_revise_primitive", revise).unwrap()["revision_id"], second);
    assert_eq!(call("blender_generate", generate).unwrap()["id"], job["id"]);
    assert_eq!(call("solidcraft_generate", solid).unwrap()["id"], cad["id"]);
    assert!(b.store.load().unwrap().state.assets.is_empty());
}

// Integrity: INV-001, INV-004, INV-009
#[test]
fn mesh_detail_is_an_undoable_replayable_layer_with_a_saved_rule() {
    let b = bench();
    let make = |v: Value| tools::call(&b.kai, "mesh_detail", v);
    let source = tools::call(
        &b.kai,
        "mesh_create_primitive",
        json!({
            "project":"試作","name":"石壁","primitive":{"shape":"box","size":[1,2,0.5]},"location":[4,3,2]
        }),
    )
    .unwrap()
    .value;
    let before = b.store.load().unwrap();
    let src = source["revision_id"].as_str().unwrap();
    let original = b.store.revision(src).unwrap();
    let mut req = json!({"project":"試作","name":"厚い石材","revision_id":src,"prompt":"北面を風化させる",
        "base_generation":source["generation"],"request_id":"wall",
        "rule":{"kind":"stone","quality":"film","seed":3,"spacing_m":0.25,"normal":[0,0,1],"direction":[0,-1,0]}});
    let result = make(req.clone()).unwrap().value;
    let id = result["revision_id"].as_str().unwrap();
    assert_ne!(id, src);
    assert_eq!(make(req.clone()).unwrap().value, result);
    assert_eq!(result["detail"]["count"], 64);
    let report = b.kai.inspect_revision(&b.store, id).unwrap();
    assert_eq!(report["matches_record"], true);
    assert_eq!(report["revision"]["provenance"]["params"], result["detail"]);
    assert_eq!(report["revision"]["provenance"]["prompt"], "北面を風化させる");
    let overlay = b.store.load_model(&b.store.revision(id).unwrap()).unwrap();
    assert!(overlay.parts.iter().all(|part| part.textures.normal.is_some() && part.textures.metallic_roughness.is_some()));
    let after = b.store.load().unwrap();
    assert_eq!(after.state.nodes.len(), 2);
    assert_eq!(after.state.nodes[1].parent.as_deref(), source["node_id"].as_str());
    assert_eq!(after.state.assets[0], before.state.assets[0]);
    assert_eq!(b.store.revision(src).unwrap(), original);
    req["rule"]["seed"] = json!(98);
    assert_eq!(make(req.clone()).err().unwrap().code, "idempotency_mismatch");
    req["request_id"] = json!("next");
    assert_eq!(make(req.clone()).err().unwrap().code, "conflict");
    req["rule"]["spacing_m"] = json!(-1);
    assert_eq!(make(req).err().unwrap().code, "invalid_argument");
    let g = b.kai.undo(&b.store, Some(after.project.generation)).unwrap();
    assert_eq!(b.store.load().unwrap().state, before.state);
    b.kai.redo(&b.store, Some(g)).unwrap();
    assert_eq!(b.store.load().unwrap().state, after.state);
}
