//! 偽の Blender。本物のワーカーと同じ約束 (request.json → report.json・display.glb・source.blend) を守る。
//! 依頼の最初の部品の名前で、失敗のしかたを選ぶ。
use kai_core::geom::{Material, Mesh, Model, Part, Primitive, Transform, glb, measure};
use serde_json::{Value, json};
use std::{fs, process::exit, thread::sleep, time::Duration};

fn main() {
    if std::env::args().any(|a| a == "--version") {
        println!("Blender 5.3.1 (fake)");
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("run") {
        return solid();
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
    if req["mode"] == "world" {
        assert!(req["sun"]["irradiance"][0].as_f64().unwrap() > 0.0 && req["camera"]["yfov"].as_f64().unwrap() > 0.0);
        glb::read(&fs::read("base.glb").unwrap()).unwrap();
        if req["lens"].is_object() {
            let w = req["width"].as_u64().unwrap() as u32;
            let h = req["height"].as_u64().unwrap() as u32;
            let image = kai_core::geom::Image::new(w, h, vec![80; (w * h * 4) as usize]);
            fs::write("render.png", image.encode().unwrap().1).unwrap();
            fs::write("report.json", json!({"ok": true, "device": "fake"}).to_string()).unwrap();
            return;
        }
        // 渡された空を、そのまま結果の画像として返す
        fs::write("render.png", b"\x89PNG fake").unwrap();
        fs::copy("sky.hdr", "linear.hdr").unwrap();
        fs::write("report.json", json!({"ok": true, "device": "fake"}).to_string()).unwrap();
        return;
    }
    if req["mode"] == "movie" {
        return movie(&req);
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
    let given = part["mesh"].is_object().then(|| {
        let triangles: Vec<[u32; 3]> = serde_json::from_value(part["mesh"]["triangles"].clone()).unwrap();
        let mut m = Mesh { positions: serde_json::from_value(part["mesh"]["positions"].clone()).unwrap(), ..Default::default() };
        // 縁を閉じ損ねたエンジンのふりをする
        let skip = usize::from(part["name"] == "torn");
        m.indices = triangles.into_iter().skip(skip).flatten().collect();
        m.compute_normals();
        m.uvs = vec![[0.0; 2]; m.positions.len()];
        size = measure::bounds_of(&m, Default::default()).unwrap().size();
        m
    });
    if part["name"] == "wrong-size" {
        size[0] *= 1.5;
    }
    let m = Model {
        parts: vec![Part {
            name: "p".into(),
            parent: None,
            object: None,
            mesh: given.unwrap_or_else(|| Primitive::Box { size }.build().unwrap()),
            material: serde_json::from_value(part["material"].clone()).unwrap_or(Material::default()),
            textures: Default::default(),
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

/// 界が読む箱だけの MP4。幅で、失敗のしかたを選ぶ。
fn movie(req: &Value) {
    let int = |k: &str| req[k].as_u64().unwrap() as u32;
    let (n, width, height) = (int("count"), int("width"), int("height"));
    for i in 0..n {
        assert!(fs::exists(format!("{}/frame-{i:05}.png", req["frames"].as_str().unwrap())).unwrap());
    }
    match width {
        66 => {
            fs::write("movie.mp4", b"half").unwrap();
            fs::write("report.json", json!({"ok": false, "error": "わざと失敗"}).to_string()).unwrap();
            exit(3);
        }
        68 => {
            fs::write("movie.mp4", b"half").unwrap();
            sleep(Duration::from_secs(60));
        }
        _ => {}
    }
    // 1 枚落とした変換のふりをする
    let made = if width == 70 { n - 1 } else { n };
    let chunk = |name: &[u8; 4], body: Vec<u8>| [&(body.len() as u32 + 8).to_be_bytes()[..], name, &body].concat();
    let ints = |v: &[u32]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
    let mut entry = vec![0u8; 78];
    entry[24..26].copy_from_slice(&(width as u16).to_be_bytes());
    entry[26..28].copy_from_slice(&(height as u16).to_be_bytes());
    let table = [
        chunk(b"stsd", [ints(&[0, 1]), chunk(b"avc1", entry)].concat()),
        chunk(b"stts", ints(&[0, 1, made, 1])),
        chunk(b"stsz", ints(&[0, 100, made])),
    ];
    let minf = chunk(b"minf", chunk(b"stbl", table.concat()));
    let media = [chunk(b"mdhd", ints(&[0, 0, 0, int("fps"), made, 0])), minf].concat();
    let file = [chunk(b"ftyp", b"isom".to_vec()), chunk(b"moov", chunk(b"trak", chunk(b"mdia", media)))].concat();
    fs::write("movie.mp4", file).unwrap();
    for (k, i) in req["check"].as_array().unwrap().iter().enumerate() {
        fs::copy(format!("{}/frame-{:05}.png", req["frames"].as_str().unwrap(), i.as_u64().unwrap()), format!("check-{k}.png")).unwrap();
    }
    fs::write("report.json", json!({"ok": true}).to_string()).unwrap();
}

/// 偽の SolidCraft。最初の箱だけを作り、本物と同じ並びで結果を返す。
fn solid() {
    let script: Vec<Value> = serde_json::from_slice(&fs::read("script.json").unwrap()).unwrap();
    let first = &script[0]["params"];
    let name = first["body_name"].as_str().unwrap();
    if name == "error" {
        fs::write("result.json", json!({"results": [], "error": {"step": 1, "error": "半径が大きすぎます"}}).to_string()).unwrap();
        exit(1);
    }
    let mm = ["length", "width", "height"].map(|k| first[k].as_f64().unwrap());
    let size = [mm[0], mm[2], mm[1]].map(|v| (v / 1000.0) as f32);
    let m = Model {
        parts: vec![Part {
            name: name.into(),
            parent: None,
            object: None,
            mesh: Primitive::Box { size }.build().unwrap(),
            material: Material::default(),
            textures: Default::default(),
        }],
        warnings: vec![],
    };
    fs::write("source.sc", b"parametric").unwrap();
    fs::write("solid.step", b"ISO-10303-21;").unwrap();
    let mut at = [0.0; 3];
    let volume = mm.iter().product::<f64>() * if name == "bad-solid" { 1.1 } else { 1.0 };
    let area = 2.0 * (mm[0] * mm[1] + mm[1] * mm[2] + mm[2] * mm[0]);
    let results: Vec<Value> = script
        .iter()
        .map(|s| {
            if s["command"] == "solid.move" {
                at = serde_json::from_value(s["params"]["translate"].clone()).unwrap();
            }
            // 頼まれた場所に置かなかった CAD のふりをする
            let c = if name == "misplaced" { [0.0; 3] } else { at };
            let edge = |k: f64| -> Vec<f64> { (0..3).map(|i| c[i] + k * mm[i] / 2.0).collect() };
            match s["command"].as_str() {
                Some("inspect.measure") => json!({
                    "bodies": [{"name": name, "closed": true, "center_of_mass": c, "bbox": {"min": edge(-1.0), "max": edge(1.0)}}],
                    "total": {"volume_mm3": volume, "area_mm2": area, "faces": 6, "edges": 12}
                }),
                _ => json!({}),
            }
        })
        .collect();
    // mm・Z が上から、m・Y が上へ
    let moved = [at[0], at[2], -at[1]].map(|v: f64| (v / 1000.0) as f32);
    let translation = if ["misplaced", "mesh-at-origin"].contains(&name) { [0.0; 3] } else { moved };
    let transform = Transform { translation, ..Default::default() };
    let node = glb::ExportNode { name: name.into(), parent: None, transform, model: Some(&m) };
    fs::write("display.glb", glb::write(&[node]).unwrap()).unwrap();
    fs::write("result.json", json!(results).to_string()).unwrap();
}
