use glam::Vec3;
use kai_geom::glb::{ExportNode, read, write};
use kai_geom::*;

fn sample_model() -> Model {
    let material =
        Material { name: "赤".into(), base_color: [0.8, 0.1, 0.05, 1.0], metallic: 0.25, roughness: 0.35, ..Default::default() };
    Model {
        parts: vec![Part {
            name: "箱".into(),
            parent: None,
            object: None,
            mesh: Primitive::Box { size: [4.0, 1.5, 2.0] }.build().unwrap(),
            material,
            textures: Default::default(),
        }],
        warnings: vec![],
    }
}

fn glb(json: serde_json::Value, bin: &[u8]) -> Vec<u8> {
    let mut t = serde_json::to_vec(&json).unwrap();
    t.resize(t.len().next_multiple_of(4), b' ');
    let mut o = b"glTF".to_vec();
    o.extend(2u32.to_le_bytes());
    o.extend(((28 + t.len() + bin.len()) as u32).to_le_bytes());
    o.extend((t.len() as u32).to_le_bytes());
    o.extend(b"JSON");
    o.extend(&t);
    o.extend((bin.len() as u32).to_le_bytes());
    o.extend(b"BIN\0");
    o.extend(bin);
    o
}

fn json_of(bytes: &[u8]) -> (serde_json::Value, Vec<u8>) {
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    (serde_json::from_slice(&bytes[20..20 + n]).unwrap(), bytes[28 + n..].to_vec())
}

// Integrity: INV-005
#[test]
fn round_trip_keeps_geometry_material_and_hierarchy() {
    let m = sample_model();
    let mut root = Transform { translation: [1.0, 2.0, 3.0], ..Default::default() };
    root.set_euler_deg([0.0, 90.0, 0.0]);
    let child = Transform { scale: [2.0, 1.0, 1.0], ..Default::default() };
    let bytes = write(&[
        ExportNode { name: "親".into(), parent: None, transform: root, model: None },
        ExportNode { name: "子".into(), parent: Some(0), transform: child, model: Some(&m) },
    ])
    .unwrap();
    let back = read(&bytes).unwrap();
    assert!(back.warnings.is_empty(), "{:?}", back.warnings);
    assert_eq!((back.parts[0].name.as_str(), back.parts[0].parent.as_deref()), ("子", Some("親")));
    assert_eq!(back.parts[0].material, m.parts[0].material);
    let r = measure(&back);
    // X を 2 倍にして Y 軸で 90 度回すと、8 m は Z 方向に出る
    for (a, b) in r.size.iter().zip([2.0, 1.5, 8.0]) {
        assert!((a - b).abs() < 1e-5, "{:?}", r.size);
    }
    assert!((r.bounds.unwrap().center() - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-5);
}

#[test]
fn mirrored_nodes_keep_outward_faces() {
    let m = sample_model();
    let t = Transform { scale: [-1.0, 1.0, 1.0], ..Default::default() };
    let back = read(&write(&[ExportNode { name: "鏡".into(), parent: None, transform: t, model: Some(&m) }]).unwrap()).unwrap();
    assert!((measure(&back).volume.unwrap() - 12.0).abs() < 1e-5);
}

// Integrity: INV-006
#[test]
fn malformed_and_external_files_are_rejected() {
    let good =
        write(&[ExportNode { name: "a".into(), parent: None, transform: Transform::default(), model: Some(&sample_model()) }]).unwrap();
    assert_eq!(read(b"not a glb").unwrap_err().code, "invalid_file");
    for cut in [4, 11, 19, 40, good.len() / 2, good.len() - 3] {
        assert!(read(&good[..cut]).is_err(), "cut {cut}");
    }
    let (doc, bin) = json_of(&good);
    let edit = |f: &dyn Fn(&mut serde_json::Value)| {
        let mut d = doc.clone();
        f(&mut d);
        read(&glb(d, &bin)).unwrap_err().code
    };
    assert_eq!(edit(&|d| d["accessors"][0]["count"] = 1_000_000.into()), "invalid_file");
    assert_eq!(edit(&|d| d["bufferViews"][0]["byteLength"] = 4_000_000_000u64.into()), "invalid_file");
    assert_eq!(edit(&|d| d["buffers"][0]["uri"] = "../../secret.bin".into()), "unsupported");
    assert_eq!(edit(&|d| d["images"] = serde_json::json!([{"uri": "file:///C:/secret.png"}])), "unsupported");
    // 自分を子に持つノード
    assert!(["limit_exceeded", "invalid_file"].contains(&edit(&|d| d["nodes"][0]["children"] = serde_json::json!([0]))));
    // 頂点の範囲を超えるインデックスと NaN
    let mut b2 = bin.clone();
    let n = b2.len();
    b2[n - 4..].copy_from_slice(&9999u32.to_le_bytes());
    assert_eq!(read(&glb(doc.clone(), &b2)).unwrap_err().code, "invalid_file");
    let mut b3 = bin.clone();
    b3[0..4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert_eq!(read(&glb(doc.clone(), &b3)).unwrap_err().code, "invalid_file");
}

// Integrity: INV-005
#[test]
fn ignored_features_are_reported() {
    let good =
        write(&[ExportNode { name: "a".into(), parent: None, transform: Transform::default(), model: Some(&sample_model()) }]).unwrap();
    let (mut d, bin) = json_of(&good);
    d["cameras"] = serde_json::json!([{"type": "perspective", "perspective": {"yfov": 1.0, "znear": 0.1}}]);
    d["extensionsUsed"] = serde_json::json!(["KHR_materials_sheen"]);
    let w = read(&glb(d, &bin)).unwrap().warnings.join("\n");
    assert!(w.contains("カメラ") && w.contains("KHR_materials_sheen"), "{w}");
}
