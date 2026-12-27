//! GLB の読み書き。対応範囲は docs/contracts/CONTRACTS.md §2。
//! 構文解析は `gltf` に任せ、範囲の確認・意味づけ・情報損失の報告は界が行う。

use crate::{GeomError, Material, Mesh, Model, Part, Transform};
use glam::Mat4;
use gltf::accessor::{DataType, Dimensions};
use serde_json::{Value, json};

pub const MAX_BYTES: usize = 512 * 1024 * 1024;
pub const MAX_VERTICES: usize = 20_000_000;
pub const MAX_TRIANGLES: usize = 10_000_000;
pub const MAX_NODES: usize = 10_000;
pub const MAX_DEPTH: usize = 64;

fn bad(m: impl Into<String>) -> GeomError {
    GeomError::new("invalid_file", m)
}
fn unsupported(m: impl Into<String>) -> GeomError {
    GeomError::new("unsupported", m)
}
fn limit(m: impl Into<String>) -> GeomError {
    GeomError::new("limit_exceeded", m)
}

/// 信用できないバイト列を読む。
pub fn read(bytes: &[u8]) -> Result<Model, GeomError> {
    if bytes.len() > MAX_BYTES {
        return Err(limit(format!("GLB が大きすぎます ({} MiB)", bytes.len() / 1024 / 1024)));
    }
    if !bytes.starts_with(b"glTF") {
        return Err(bad("GLB ではありません"));
    }
    // 事前に範囲を確かめたうえで、解析ライブラリの想定外の停止も失敗として受け止める
    std::panic::catch_unwind(|| read_inner(bytes)).unwrap_or_else(|_| Err(bad("GLB の内部構造が壊れています")))
}

fn read_inner(bytes: &[u8]) -> Result<Model, GeomError> {
    let doc = gltf::Gltf::from_slice(bytes).map_err(|e| bad(format!("GLB を解析できません: {e}")))?;
    if let Some(x) = doc.extensions_required().next() {
        return Err(unsupported(format!("必須の拡張 {x} には未対応です")));
    }
    for b in doc.buffers() {
        if let gltf::buffer::Source::Uri(_) = b.source() {
            return Err(unsupported("外部ファイルや data URI のバッファは読みません。1 つの GLB にまとめてください"));
        }
    }
    for i in doc.images() {
        if let gltf::image::Source::Uri { uri, .. } = i.source()
            && !uri.starts_with("data:")
        {
            return Err(unsupported("外部画像を参照する GLB は読みません"));
        }
    }
    let blob = doc.blob.as_deref().unwrap_or(&[]);
    for v in doc.views() {
        if v.offset().checked_add(v.length()).is_none_or(|end| end > blob.len()) {
            return Err(bad("バッファの範囲外を指しています"));
        }
    }
    for a in doc.accessors() {
        if a.sparse().is_some() {
            return Err(unsupported("sparse アクセサには未対応です"));
        }
        let Some(v) = a.view() else { return Err(unsupported("データの無いアクセサには未対応です")) };
        let stride = v.stride().unwrap_or(a.size());
        let end = a
            .count()
            .checked_sub(1)
            .and_then(|n| n.checked_mul(stride))
            .and_then(|n| n.checked_add(a.size()))
            .and_then(|n| n.checked_add(a.offset()));
        if end.is_none_or(|e| e > v.length()) || stride < a.size() {
            return Err(bad("アクセサがバッファの範囲外を指しています"));
        }
    }

    if doc.nodes().count() > MAX_NODES {
        return Err(limit("ノードが多すぎます"));
    }
    let mut warnings: Vec<String> = Vec::new();
    let mut warn = |c: bool, m: &str| {
        if c && !warnings.iter().any(|w| w == m) {
            warnings.push(m.to_string());
        }
    };
    warn(doc.textures().count() > 0, "テクスチャは表示に使いません (係数の色だけを使います)");
    warn(doc.animations().count() > 0, "アニメーションは読み込みません");
    warn(doc.skins().count() > 0, "スキン (骨) は読み込みません。初期姿勢の形状になります");
    warn(doc.cameras().count() > 0, "カメラは読み込みません");
    let exts: Vec<&str> = doc.extensions_used().collect();
    warn(!exts.is_empty(), &format!("未対応の拡張を無視しました: {}", exts.join(", ")));

    let scene = doc.default_scene().or_else(|| doc.scenes().next()).ok_or_else(|| bad("シーンがありません"))?;
    warn(doc.scenes().count() > 1, "複数のシーンのうち既定の 1 つだけを読み込みました");

    let mut parts = Vec::new();
    let (mut verts, mut tris, mut visited) = (0usize, 0usize, 0usize);
    let mut stack: Vec<(gltf::Node, Mat4, Option<String>, usize)> = scene.nodes().map(|n| (n, Mat4::IDENTITY, None, 0)).collect();
    stack.reverse();
    while let Some((node, parent, parent_name, depth)) = stack.pop() {
        visited += 1;
        // 親子が循環する壊れたファイルでも止まる
        if depth > MAX_DEPTH || visited > MAX_NODES {
            return Err(limit("ノードの階層が深すぎるか、循環しています"));
        }
        let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        if !world.is_finite() {
            return Err(bad("ノードの変換に異常な数値があります"));
        }
        let name = node.name().map(str::to_owned).unwrap_or_else(|| format!("node{}", node.index()));
        if let Some(mesh) = node.mesh() {
            let many = mesh.primitives().count() > 1;
            for prim in mesh.primitives() {
                if prim.mode() != gltf::mesh::Mode::Triangles {
                    warn(true, "三角形リスト以外の形状を無視しました");
                    continue;
                }
                warn(prim.morph_targets().count() > 0, "モーフは読み込みません");
                let Some(pos) = prim.get(&gltf::Semantic::Positions) else {
                    warn(true, "位置を持たない形状を無視しました");
                    continue;
                };
                if pos.data_type() != DataType::F32 || pos.dimensions() != Dimensions::Vec3 {
                    return Err(bad("位置のデータ型が不正です"));
                }
                verts += pos.count();
                tris += prim.indices().map(|a| a.count()).unwrap_or(pos.count()) / 3;
                if verts > MAX_VERTICES || tris > MAX_TRIANGLES {
                    return Err(limit("頂点または三角形が多すぎます"));
                }
                for (sem, _) in prim.attributes() {
                    warn(matches!(sem, gltf::Semantic::Colors(_)), "頂点カラーは表示に使いません");
                }
                let reader = prim.reader(|b| (b.index() == 0).then_some(blob));
                let mut mesh = Mesh {
                    positions: reader.read_positions().ok_or_else(|| bad("位置を読めません"))?.collect(),
                    ..Default::default()
                };
                mesh.indices = match reader.read_indices() {
                    Some(i) => i.into_u32().collect(),
                    None => (0..mesh.positions.len() as u32).collect(),
                };
                if !mesh.indices.len().is_multiple_of(3) || mesh.indices.iter().any(|i| *i as usize >= mesh.positions.len()) {
                    return Err(bad("インデックスが頂点の範囲外です"));
                }
                if mesh.positions.iter().flatten().any(|v| !v.is_finite()) {
                    return Err(bad("座標に異常な数値 (NaN・無限大) があります"));
                }
                match reader.read_normals() {
                    Some(n) => mesh.normals = n.collect(),
                    None => mesh.compute_normals(),
                }
                if mesh.normals.len() != mesh.positions.len() || mesh.normals.iter().flatten().any(|v| !v.is_finite()) {
                    warn(true, "法線が不正だったため計算し直しました");
                    mesh.compute_normals();
                }
                mesh.uvs = reader.read_tex_coords(0).map(|u| u.into_f32().collect()).unwrap_or_default();
                mesh.uvs.resize(mesh.positions.len(), [0.0; 2]);
                let m = prim.material();
                let pbr = m.pbr_metallic_roughness();
                parts.push(Part {
                    name: if many { format!("{name}#{}", prim.index()) } else { name.clone() },
                    parent: parent_name.clone(),
                    object: many.then(|| name.clone()),
                    mesh: mesh.transformed(world),
                    material: Material {
                        name: m.name().unwrap_or("材質なし").to_owned(),
                        base_color: pbr.base_color_factor(),
                        metallic: pbr.metallic_factor(),
                        roughness: pbr.roughness_factor(),
                        emissive: m.emissive_factor(),
                        double_sided: m.double_sided(),
                    },
                });
            }
        }
        let children: Vec<_> = node.children().collect();
        for c in children.into_iter().rev() {
            stack.push((c, world, Some(name.clone()), depth + 1));
        }
    }
    if parts.is_empty() {
        return Err(bad("表示できる形状がありません"));
    }
    Ok(Model { parts, warnings })
}

/// 書き出す 1 つのノード。`parent` は同じ配列の番号。
pub struct ExportNode<'a> {
    pub name: String,
    pub parent: Option<usize>,
    pub transform: Transform,
    pub model: Option<&'a Model>,
}

pub fn write(nodes: &[ExportNode]) -> Result<Vec<u8>, GeomError> {
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut meshes, mut materials) = (vec![], vec![], vec![], Vec::<Value>::new());
    let mut out_nodes: Vec<Value> = Vec::new();
    let mut push = |bytes: Vec<u8>, target: u32, mut acc: Value| -> usize {
        views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len(), "target": target}));
        bin.extend(bytes);
        acc["bufferView"] = json!(views.len() - 1);
        accessors.push(acc);
        accessors.len() - 1
    };
    for n in nodes {
        n.transform.check()?;
        let mut v = json!({"name": n.name, "translation": n.transform.translation,
            "rotation": n.transform.quat().to_array(), "scale": n.transform.scale});
        if let Some(model) = n.model {
            let mut prims = Vec::new();
            for p in &model.parts {
                let m = &p.mesh;
                let b = crate::measure::bounds_of(m, Mat4::IDENTITY).ok_or_else(|| bad("空の形状は書き出せません"))?;
                let f3 = |d: &[[f32; 3]]| d.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
                let n = m.positions.len();
                let pos =
                    push(f3(&m.positions), 34962, json!({"componentType": 5126, "count": n, "type": "VEC3", "min": b.min, "max": b.max}));
                let nor = push(f3(&m.normals), 34962, json!({"componentType": 5126, "count": n, "type": "VEC3"}));
                let uv = push(
                    m.uvs.iter().flatten().flat_map(|v| v.to_le_bytes()).collect(),
                    34962,
                    json!({"componentType": 5126, "count": n, "type": "VEC2"}),
                );
                let idx = push(
                    m.indices.iter().flat_map(|v| v.to_le_bytes()).collect(),
                    34963,
                    json!({"componentType": 5125, "count": m.indices.len(), "type": "SCALAR"}),
                );
                let mat = json!({"name": p.material.name, "doubleSided": p.material.double_sided,
                    "emissiveFactor": p.material.emissive.map(|v| v.min(1.0)),
                    "pbrMetallicRoughness": {"baseColorFactor": p.material.base_color, "metallicFactor": p.material.metallic, "roughnessFactor": p.material.roughness}});
                let mi = materials.iter().position(|x| *x == mat).unwrap_or_else(|| {
                    materials.push(mat);
                    materials.len() - 1
                });
                prims.push(
                    json!({"attributes": {"POSITION": pos, "NORMAL": nor, "TEXCOORD_0": uv}, "indices": idx, "material": mi, "mode": 4}),
                );
            }
            meshes.push(json!({"name": n.name, "primitives": prims}));
            v["mesh"] = json!(meshes.len() - 1);
        }
        out_nodes.push(v);
    }
    let mut roots = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        match n.parent {
            Some(p) if p < nodes.len() && p != i => match out_nodes[p].get_mut("children").and_then(Value::as_array_mut) {
                Some(c) => c.push(json!(i)),
                None => out_nodes[p]["children"] = json!([i]),
            },
            _ => roots.push(i),
        }
    }
    if meshes.is_empty() {
        return Err(GeomError::new("invalid_argument", "書き出す形状がありません"));
    }
    let doc = json!({
        "asset": {"version": "2.0", "generator": concat!("kai ", env!("CARGO_PKG_VERSION"))},
        "scene": 0, "scenes": [{"nodes": roots}], "nodes": out_nodes, "meshes": meshes, "materials": materials,
        "accessors": accessors, "bufferViews": views, "buffers": [{"byteLength": bin.len()}],
    });
    let mut text = serde_json::to_vec(&doc).expect("json");
    text.resize(text.len().next_multiple_of(4), b' ');
    let total = 12 + 8 + text.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    for v in [2u32, total as u32, text.len() as u32, 0x4E4F_534A] {
        out.extend(v.to_le_bytes());
    }
    out.extend(text);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(0x004E_4942u32.to_le_bytes());
    out.extend(bin);
    Ok(out)
}
