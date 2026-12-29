use crate::Client;
use serde_json::json;

#[test]
fn protocol_basics_and_errors() {
    let d = tempfile::tempdir().unwrap();
    let mut c = Client::start(d.path());
    let tools = c.ask("tools/list", json!({}))["result"]["tools"].clone();
    assert_eq!(tools.as_array().unwrap().len(), kai_core::tools::all().len());
    let annotations = |name: &str| &tools.as_array().unwrap().iter().find(|t| t["name"] == name).unwrap()["annotations"];
    assert_eq!(annotations("world_window_send")["openWorldHint"], true);
    assert_eq!(annotations("world_window_send")["readOnlyHint"], false);
    assert_eq!(annotations("world_window_plan")["openWorldHint"], false);
    assert_eq!(annotations("world_window_plan")["readOnlyHint"], true);
    assert!(c.ask("ping", json!({}))["result"].is_object());
    assert_eq!(c.ask("resources/list", json!({}))["error"]["code"], -32601);
    c.raw("{ broken");
    assert_eq!(c.read()["error"]["code"], -32700);
    c.raw("[]");
    assert_eq!(c.read()["error"]["code"], -32600);
    let (err, v) = c.tool("no_such_tool", json!({}));
    assert!(err && v["error"]["code"] == "unknown_tool");
    // 壊れた入力のあとも使える
    c.ok("project_list", json!({}));
}

// Integrity: INV-009
#[test]
fn shot_plan_round_trips_from_mcp_to_cli_without_null_arguments() {
    let d = tempfile::tempdir().unwrap();
    let mut c = Client::start(d.path());
    c.ok("project_create", json!({"project":"測定"}));
    let w = c.ok("world_create", json!({"project":"測定","name":"谷"}))["world_id"].clone();
    c.ok(
        "world_edit",
        json!({"project":"測定","world_id":w,"base_generation":1,
        "operations":[{"op":"set_camera","name":"俯瞰","location":[0,2,0],"look_at":[0,0,0]}]}),
    );
    let info = c.ok("world_inspect", json!({"project":"測定","world_id":w}));
    let shot = c.ok(
        "world_plan_shot",
        json!({"project":"測定","world_id":w,"camera_id":info["active_camera"],
        "base_generation":info["generation"],"target_m":[0,0,0],"width":640,"height":360,
        "fps":24,"shutter_deg":180,"lens":{"f_stop":4,"focus_distance_m":2}}),
    );
    let mut plan = shot["plan"].clone();
    assert!(plan.get("time").is_none() && plan.get("rack").is_none());
    plan["project"] = json!("測定");
    let cli = std::process::Command::new(env!("CARGO_BIN_EXE_kai-cli"))
        .arg("--workspace")
        .arg(d.path())
        .args(["call", "world_plan_shot", &plan.to_string()])
        .output()
        .unwrap();
    assert!(cli.status.success(), "{}", String::from_utf8_lossy(&cli.stderr));
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&cli.stdout).unwrap(), shot);
}

// Integrity: INV-009
#[test]
fn mcp_cli_and_library_agree() {
    let d = tempfile::tempdir().unwrap();
    let mut c = Client::start(d.path());
    c.ok("project_create", json!({"project": "共有"}));
    let made = c.ok(
        "mesh_create_primitive",
        json!({"project": "共有", "name": "柱", "primitive": {"shape": "cylinder", "radius": 0.25, "height": 3.0}}),
    );
    assert_eq!(made["revision"]["size_m"], json!([0.5, 3.0, 0.5]));
    let mcp = c.ok("scene_inspect", json!({"project": "共有"}));
    let cli = std::process::Command::new(env!("CARGO_BIN_EXE_kai-cli"))
        .arg("--workspace")
        .arg(d.path())
        .args(["call", "scene_inspect", "{\"project\":\"共有\"}"])
        .output()
        .unwrap();
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&cli.stdout).unwrap(), mcp);
    let ui = kai_core::Kai::new(d.path().into(), "ui");
    assert_eq!(ui.inspect_scene(&ui.open_project("共有").unwrap()).unwrap(), mcp);
}

// Integrity: INV-010
#[test]
fn logs_do_not_contain_user_content() {
    let d = tempfile::tempdir().unwrap();
    let mut c = Client::start(d.path());
    c.ok("project_create", json!({"project": "ひみつ計画"}));
    c.ok(
        "mesh_create_primitive",
        json!({"project": "ひみつ計画", "name": "極秘部品", "prompt": "sk-secret", "primitive": {"shape": "box", "size": [1, 1, 1]}}),
    );
    c.tool("ひみつのツール", json!({}));
    let log = c.close();
    assert_eq!(log.lines().count(), 3, "{log}");
    for s in ["ひみつ", "極秘", "secret"] {
        assert!(!log.contains(s), "{log}");
    }
}

#[test]
fn both_client_configs_point_to_the_same_server() {
    let d = tempfile::tempdir().unwrap();
    let run = |c: &str| {
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_kai-cli"))
            .arg("--workspace")
            .arg(d.path())
            .args(["mcp-config", c])
            .output()
            .unwrap();
        assert!(o.status.success());
        String::from_utf8(o.stdout).unwrap()
    };
    let claude: serde_json::Value = serde_json::from_str(&run("claude")).unwrap();
    let k = &claude["mcpServers"]["kai"];
    let codex = run("codex");
    assert!(codex.contains(&format!("command = '{}'", k["command"].as_str().unwrap())));
    assert!(codex.contains(&format!("args = ['--workspace', '{}', 'mcp']", k["args"][1].as_str().unwrap())));
}

// Integrity: INV-016
#[test]
fn the_standard_place_is_made_only_by_the_installer() {
    let d = tempfile::tempdir().unwrap();
    let run = |args: &[&str], other: Option<&std::path::Path>| {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_kai-cli"));
        c.args(args).env("LOCALAPPDATA", d.path()).env("USERPROFILE", d.path()).env_remove("KAI_WORKSPACE");
        if let Some(p) = other {
            c.env("KAI_WORKSPACE", p);
        }
        let o = c.output().unwrap();
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    let create = ["call", "project_create", "{\"project\":\"試作\"}"];
    for args in [&create[..], &["call", "project_list"], &["takeover"]] {
        let (ok, text) = run(args, None);
        assert!(!ok && text.contains("workspace_missing"), "{args:?}: {text}");
    }
    assert!(run(&["doctor"], None).1.contains("[--] 保存先"));
    let (ok, text) = run(&["mcp-config", "claude"], None);
    assert!(ok && !text.contains("--workspace"), "{text}");
    assert!(!d.path().join("Kai").exists());

    // 指定した場所は、無ければ作る
    let other = d.path().join("別の場所");
    assert!(run(&create, Some(&other)).0);
    assert!(other.join("試作").is_dir() && !d.path().join("Kai").exists());

    // インストーラーが作った後は使える
    std::fs::create_dir_all(d.path().join("Kai").join("Works")).unwrap();
    assert!(run(&create, None).0);
    assert!(d.path().join("Kai/Works/試作").is_dir());
}
