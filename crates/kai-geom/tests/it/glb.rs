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

fn clips_fixture() -> (serde_json::Value, Vec<u8>) {
    let doc = serde_json::json!({
        "asset":{"version":"2.0"},
        "nodes":[{"name":"Wing.L","translation":[12,0,0],"scale":[3,3,3]},{}],
        "animations":[{
            "name":"Fly",
            "channels":[{"sampler":0,"target":{"node":0,"path":"rotation"}}],
            "samplers":[{"input":0,"output":1}]
        }],
        "buffers":[{"byteLength":40}],
        "bufferViews":[{"buffer":0,"byteLength":8},{"buffer":0,"byteOffset":8,"byteLength":32}],
        "accessors":[
            {"bufferView":0,"componentType":5126,"count":2,"type":"SCALAR","min":[2],"max":[4]},
            {"bufferView":1,"componentType":5126,"count":2,"type":"VEC4"}
        ]
    });
    let bin = [2.0, 4.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0].into_iter().flat_map(f32::to_le_bytes).collect();
    (doc, bin)
}

// Integrity: INV-005
#[test]
fn clips_keep_local_rotations_and_absolute_seconds() {
    use serde_json::json;
    let (mut doc, mut bin) = clips_fixture();
    let mut second = doc["animations"][0].clone();
    second.as_object_mut().unwrap().remove("name");
    second["channels"][0]["target"]["node"] = json!(1);
    second["samplers"][0]["interpolation"] = json!("LINEAR");
    doc["animations"].as_array_mut().unwrap().push(second);
    doc["animations"][0]["channels"].as_array_mut().unwrap().push(json!({"sampler":1,"target":{"node":0,"path":"translation"}}));
    doc["animations"][0]["samplers"].as_array_mut().unwrap().push(json!({"input":0,"output":2}));
    doc["accessors"].as_array_mut().unwrap().push(json!({"bufferView":2,"componentType":5126,"count":2,"type":"VEC3"}));
    doc["bufferViews"].as_array_mut().unwrap().push(json!({"buffer":0,"byteOffset":40,"byteLength":24}));
    doc["buffers"][0]["byteLength"] = json!(64);
    bin.extend([1.0_f32; 6].into_iter().flat_map(f32::to_le_bytes));
    let clips = clips::read(&glb(doc.clone(), &bin)).unwrap();
    assert_eq!(clips.len(), 2);
    let a = &clips[0];
    assert_eq!((a.animation, a.node, a.name.as_str(), a.target.as_str()), (0, 0, "Fly", "Wing.L"));
    let b = &clips[1];
    assert_eq!((b.animation, b.node, b.name.as_str(), b.target.as_str()), (1, 1, "animation_1", "node_1"));
    assert_eq!(a.keys, b.keys);
    assert_eq!(a.keys.iter().map(|k| k.time).collect::<Vec<_>>(), [2.0, 4.0]);
    assert!(a.keys.iter().all(|k| k.ease == Ease::Linear && k.transform.translation == [0.0; 3] && k.transform.scale == [1.0; 3]));
    let middle = sample(&a.keys, 3.0).unwrap().quat() * Vec3::Z;
    assert!(middle.distance(Vec3::X) < 1e-5);
    doc["animations"] = json!([]);
    assert!(clips::read(&glb(doc, &bin)).unwrap().is_empty());
}

// Integrity: INV-005
#[test]
fn clips_reject_invalid_and_unsupported_rotations() {
    use serde_json::json;
    let (doc, bin) = clips_fixture();
    for (offset, value) in [(0, -1.0_f32), (4, 2.0), (4, 1.0), (4, 86401.0), (0, f32::NAN), (8, f32::INFINITY), (20, 0.0), (20, 1.1)] {
        let mut data = bin.clone();
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        assert_eq!(clips::read(&glb(doc.clone(), &data)).unwrap_err().code, "invalid_file");
    }
    for mode in ["STEP", "CUBICSPLINE"] {
        let mut d = doc.clone();
        d["animations"][0]["samplers"][0]["interpolation"] = json!(mode);
        assert_eq!(clips::read(&glb(d, &bin)).unwrap_err().code, "unsupported");
    }
    for (ptr, value) in [
        ("/animations/0/channels/0/target/node", json!(2)),
        ("/animations/0/channels/0/target/path", json!("invalid")),
        ("/animations/0/channels", json!([doc["animations"][0]["channels"][0], doc["animations"][0]["channels"][0]])),
        ("/accessors/1/count", json!(1)),
        ("/accessors/1/type", json!("VEC3")),
        ("/bufferViews/1/byteOffset", json!(12)),
        ("/buffers/0/byteLength", json!(39)),
    ] {
        let mut d = doc.clone();
        *d.pointer_mut(ptr).unwrap() = value;
        assert!(clips::read(&glb(d, &bin)).is_err(), "{ptr}");
    }
}

// Integrity: INV-006
#[test]
fn clips_reject_external_references_and_oversized_inputs() {
    use serde_json::json;
    let (doc, bin) = clips_fixture();
    let mut d = doc.clone();
    d["buffers"][0]["uri"] = json!("../outside.bin");
    assert_eq!(clips::read(&glb(d, &bin)).unwrap_err().code, "unsupported");
    let mut d = doc.clone();
    d["images"] = json!([{"uri":"../outside.png"}]);
    assert_eq!(clips::read(&glb(d, &bin)).unwrap_err().code, "unsupported");
    let mut d = doc.clone();
    d["images"] = json!([{"uri":"../outside.png","bufferView":1,"mimeType":"image/png"}]);
    assert_eq!(clips::read(&glb(d, &bin)).unwrap_err().code, "invalid_file");
    let mut d = doc.clone();
    d["nodes"][0]["name"] = json!("x".repeat(257));
    assert_eq!(clips::read(&glb(d, &bin)).unwrap_err().code, "limit_exceeded");
    let mut d = doc.clone();
    d["animations"] = json!(vec![doc["animations"][0].clone(); 1025]);
    assert_eq!(clips::read(&glb(d, &bin)).unwrap_err().code, "limit_exceeded");
    // 同じ時刻と回転を共有していても、展開後の件数で制限する。
    for (n, copies) in [(10_001, 1), (10_000, 11)] {
        let mut d = doc.clone();
        d["animations"] = json!(vec![doc["animations"][0].clone(); copies]);
        d["buffers"][0]["byteLength"] = json!(20 * n);
        d["bufferViews"] = json!([{"buffer":0,"byteLength":4*n},{"buffer":0,"byteOffset":4*n,"byteLength":16*n}]);
        d["accessors"][0]["count"] = json!(n);
        d["accessors"][0]["min"] = json!([0]);
        d["accessors"][0]["max"] = json!([n - 1]);
        d["accessors"][1]["count"] = json!(n);
        let times = (0..n).map(|i| i as f32);
        let rotations = (0..n).flat_map(|_| [0.0, 0.0, 0.0, 1.0]);
        let data: Vec<_> = times.chain(rotations).flat_map(f32::to_le_bytes).collect();
        assert_eq!(clips::read(&glb(d, &data)).unwrap_err().code, "limit_exceeded");
    }
    let mut bytes = glb(doc, &bin);
    bytes.pop();
    assert_eq!(clips::read(&bytes).unwrap_err().code, "invalid_file");
}
