//! 偽の Blender。本物のワーカーと同じ約束 (request.json → report.json・display.glb・source.blend) を守る。
//! 依頼の最初の部品の名前で、失敗のしかたを選ぶ。
use kai_core::geom::{Material, Model, Part, Primitive, Transform, glb, measure};
use serde_json::{Value, json};
use std::{fs, process::exit, thread::sleep, time::Duration};

fn main() {
    if std::env::args().any(|a| a == "--version") {
        println!("Blender 5.3.1 (fake)");
        return;
    }
    if std::env::args().any(|a| a == "--sleep") {
        sleep(Duration::from_secs(60));
        return;
    }
    let req: Value = serde_json::from_slice(&fs::read("request.json").unwrap()).unwrap();
    // 鍵や利用者の PATH が子プロセスに渡っていないことを、ログから確かめられるようにする
    for (k, _) in std::env::vars() {
        println!("ENV {k}");
    }
    println!("KAI_PROGRESS {}", json!({"progress": 0.5, "message": "偽のエンジンで作成中"}));
    if req["mode"] == "render" {
        fs::write("render.png", b"\x89PNG fake").unwrap();
        fs::write("report.json", json!({"ok": true, "device": "fake"}).to_string()).unwrap();
        return;
    }
    let part = &req["parts"][0];
    match part["name"].as_str().unwrap_or("") {
        "crash" => {
            fs::write("display.glb", b"glTF broken").unwrap();
            exit(11);
        }
        "error" => {
            fs::write("report.json", json!({"ok": false, "error": "わざと失敗"}).to_string()).unwrap();
            exit(3);
        }
        "hang" => {
            let mut c = std::process::Command::new(std::env::current_exe().unwrap()).arg("--sleep").spawn().unwrap();
            fs::write("grandchild.pid", c.id().to_string()).unwrap();
            let _ = c.wait();
        }
        "slow" => sleep(Duration::from_millis(1200)),
        "silent" => return,
        "broken-glb" => {
            fs::write("display.glb", b"glTF broken").unwrap();
            fs::write("source.blend", b"BLENDER fake").unwrap();
            fs::write("report.json", json!({"ok": true}).to_string()).unwrap();
            return;
        }
        _ => {}
    }
    let mut size: [f32; 3] = serde_json::from_value(part["size"].clone()).unwrap_or([1.0; 3]);
    let asked = size;
    if part["name"] == "wrong-size" {
        size[0] *= 1.5;
    }
    let m = Model {
        parts: vec![Part {
            name: "p".into(),
            parent: None,
            object: None,
            mesh: Primitive::Box { size }.build().unwrap(),
            material: serde_json::from_value(part["material"].clone()).unwrap_or(Material::default()),
        }],
        warnings: vec![],
    };
    let mut placed = Transform { translation: serde_json::from_value(part["location"].clone()).unwrap_or_default(), ..Default::default() };
    // 寸法と位置は正しいまま、向きだけを間違える
    if part["name"] != "unturned" {
        placed.set_euler_deg(serde_json::from_value(part["rotation_deg"].clone()).unwrap_or_default());
    }
    let bytes = glb::write(&[glb::ExportNode { name: "p".into(), parent: None, transform: placed, model: Some(&m) }]).unwrap();
    let r = measure(&glb::read(&bytes).unwrap());
    fs::write("display.glb", bytes).unwrap();
    if req["save_source"] == true {
        fs::write("source.blend", b"BLENDER fake").unwrap();
    }
    let measured =
        if part["name"] == "no-measure" { Value::Null } else { json!({"size": r.size, "triangles": r.triangles, "area": r.area}) };
    let parts = if part.is_null() {
        json!([])
    } else {
        json!([{"requested": part["name"], "object": "p", "size": size, "outer": size, "location": part["location"]}])
    };
    let _ = asked;
    fs::write("report.json", json!({"ok": true, "measured": measured, "parts": parts, "warnings": []}).to_string()).unwrap();
}
