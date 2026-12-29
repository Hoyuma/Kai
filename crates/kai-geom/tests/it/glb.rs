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

fn write_box(model: &Model) -> Vec<u8> {
    write(&[ExportNode { name: "a".into(), parent: None, transform: Transform::default(), model: Some(model) }]).unwrap()
}

// Integrity: INV-005
#[test]
fn transmission_preserves_source_alpha_and_glb_constants() {
    use serde_json::json;
    let original = sample_model();
    let plain = write_box(&original);
    let (mut doc, bin) = json_of(&plain);
    assert!(doc.get("extensionsUsed").is_none());
    doc["extensionsUsed"] = json!(["KHR_materials_clearcoat", "KHR_materials_transmission", "KHR_materials_ior"]);
    doc["materials"][0]["extensions"] = json!({
        "KHR_materials_clearcoat":{"clearcoatFactor":0.2},
        "KHR_materials_transmission":{"transmissionFactor":1},
        "KHR_materials_ior":{"ior":1.376}
    });
    for mode in [AlphaMode::Opaque, AlphaMode::Blend, AlphaMode::Mask] {
        doc["materials"][0]["alphaMode"] = json!(match mode {
            AlphaMode::Opaque => "OPAQUE",
            AlphaMode::Blend => "BLEND",
            AlphaMode::Mask => "MASK",
        });
        doc["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"][3] = json!(0.22);
        let first = read(&glb(doc.clone(), &bin)).unwrap();
        let material = &first.parts[0].material;
        assert_eq!(material.alpha_mode, mode);
        assert_eq!(material.base_color[3], 0.22);
        assert_eq!((material.transmission, material.ior), (Some(1.0), Some(1.376)));
        if mode == AlphaMode::Opaque {
            assert_eq!(material.world_alpha_mode(), AlphaMode::Blend);
            assert!((material.world_opacity().unwrap() - 0.18).abs() < 1e-6);
        } else {
            assert_eq!(material.world_alpha_mode(), mode);
            assert_eq!(material.world_opacity(), None);
        }
        let exported = write_box(&first);
        assert_eq!(json_of(&exported).0["extensionsUsed"], doc["extensionsUsed"]);
        let back = read(&exported).unwrap();
        assert_eq!(&back.parts[0].material, material);
        let saved = json!(material);
        assert!(saved.get("ior").is_none() && saved.get("transmission").is_none());
    }
    assert_eq!(write_box(&read(&plain).unwrap()), plain);
}

// Integrity: INV-005
#[test]
fn transmission_rejects_invalid_coefficients_and_warns_on_textures() {
    use serde_json::json;
    let (mut doc, bin) = json_of(&write_box(&sample_model()));
    doc["extensionsUsed"] = json!(["KHR_materials_transmission", "KHR_materials_ior"]);
    let mut parse = |t, i| {
        doc["materials"][0]["extensions"] = json!({"KHR_materials_transmission":t, "KHR_materials_ior":i});
        read(&glb(doc.clone(), &bin))
    };
    let defaults = parse(json!({}), json!({})).unwrap();
    let m = &defaults.parts[0].material;
    assert_eq!((m.transmission, m.ior, m.world_alpha_mode()), (Some(0.0), Some(1.5), AlphaMode::Opaque));
    let textured = parse(json!({"transmissionFactor":0.7, "transmissionTexture":{"index":0}}), json!({"ior":0})).unwrap();
    assert_eq!(textured.parts[0].material.transmission, Some(0.7));
    assert!(textured.warnings.iter().any(|w| w.contains("透過のテクスチャ")));
    assert!(textured.warnings.iter().any(|w| w.contains("屈折率 0")));
    for invalid in [json!(-0.1), json!(1.00000001), json!(null), json!("1")] {
        assert!(parse(json!({"transmissionFactor":invalid}), json!({})).is_err());
    }
    for invalid in [json!(-1), json!(0.99999999), json!(1e50), json!([])] {
        assert!(parse(json!({}), json!({"ior":invalid})).is_err());
    }
    assert!(parse(json!(false), json!({})).is_err());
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
