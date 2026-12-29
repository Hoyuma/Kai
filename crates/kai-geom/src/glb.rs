//! GLB の読み書き。対応範囲は docs/contracts/CONTRACTS.md §2。
//! 構文解析は `gltf` に任せ、範囲の確認・意味づけ・情報損失の報告は界が行う。

use crate::texture::{Image, MAX_PIXEL_BYTES, Texture, Textures, Wrap};
use crate::{AlphaMode, GeomError, Material, Mesh, Model, Part, Transform};
use glam::Mat4;
use gltf::accessor::{DataType, Dimensions};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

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

/// 静止形状と回転クリップで共通の参照先・範囲検査。
pub(crate) fn check_layout(doc: &gltf::Document, blob: &[u8]) -> Result<(), GeomError> {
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
    Ok(())
}

fn read_inner(bytes: &[u8]) -> Result<Model, GeomError> {
    let doc = gltf::Gltf::from_slice(bytes).map_err(|e| bad(format!("GLB を解析できません: {e}")))?;
    let blob = doc.blob.as_deref().unwrap_or(&[]);
    check_layout(&doc, blob)?;
    let mut warnings: Vec<String> = Vec::new();
    let mut warn = |c: bool, m: &str| {
        if c && !warnings.iter().any(|w| w == m) {
            warnings.push(m.to_string());
        }
    };
    let (images, lost) = read_images(&doc, blob);
    for l in lost {
        warn(true, &l);
    }
    warn(doc.animations().count() > 0, "自動では動きません。GLB の LINEAR 回転は世界の「動きのライブラリ」で転用できます");
    warn(doc.skins().count() > 0, "スキン (骨) は読み込みません。初期姿勢の形状になります");
    warn(doc.cameras().count() > 0, "カメラは読み込みません");
    let exts: Vec<&str> = doc.extensions_used().filter(|e| !matches!(*e, CLEARCOAT | TRANSMISSION | IOR)).collect();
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
                if let Some(uv) = reader.read_tex_coords(1) {
                    mesh.uvs1 = uv.into_f32().collect();
                    mesh.uvs1.resize(mesh.positions.len(), [0.0; 2]);
                }
                if mesh.uvs.iter().chain(&mesh.uvs1).flatten().any(|v| !v.is_finite()) {
                    warn(true, "UV が不正だったため 0 にしました");
                    mesh.uvs.iter_mut().chain(&mut mesh.uvs1).filter(|v| !v.iter().all(|x| x.is_finite())).for_each(|v| *v = [0.0; 2]);
                }
                let m = prim.material();
                let pbr = m.pbr_metallic_roughness();
                let textures = read_textures(&m, &images);
                warn(
                    textures.normal.is_some() && prim.get(&gltf::Semantic::Tangents).is_some(),
                    "接線 (TANGENT) は使わず、UV から計算します",
                );
                let trans = m.extension_value(TRANSMISSION);
                let transmission = optical_factor(trans, "transmissionFactor", 0.0, |v| (0.0..=1.0).contains(&v))?;
                let ior = optical_factor(m.extension_value(IOR), "ior", 1.5, |v| v == 0.0 || v >= 1.0)?;
                warn(trans.is_some_and(|t| t.get("transmissionTexture").is_some()), "透過のテクスチャは使いません。係数だけを使います");
                warn(
                    transmission.is_some_and(|v| v > 0.0) || ior.is_some(),
                    "界は屈折を描きません。世界・造形・棚の 3D では OPAQUE の透過係数をアルファ混合で近似し、Cycles には元の材質を渡します",
                );
                warn(ior == Some(0.0), "特殊な屈折率 0 は GLB で保持しますが、Cycles での再現は未確認です");
                let coat = m.extension_value(CLEARCOAT);
                let coat_factor = |k: &str| coat.and_then(|c| c[k].as_f64()).unwrap_or(0.0).clamp(0.0, 1.0) as f32;
                warn(
                    coat.is_some_and(|c| c.as_object().is_some_and(|o| o.keys().any(|k| k.ends_with("Texture")))),
                    "クリアコートのテクスチャは使いません",
                );
                warn(
                    m.alpha_mode() == gltf::material::AlphaMode::Mask && m.alpha_cutoff().is_some_and(|c| (c - 0.5).abs() > 1.0e-3),
                    "切り抜きのしきい値は 0.5 として扱います",
                );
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
                        alpha_mode: match m.alpha_mode() {
                            gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
                            gltf::material::AlphaMode::Mask => AlphaMode::Mask,
                            gltf::material::AlphaMode::Blend => AlphaMode::Blend,
                        },
                        clearcoat: coat_factor("clearcoatFactor"),
                        clearcoat_roughness: coat_factor("clearcoatRoughnessFactor"),
                        transmission,
                        ior,
                    },
                    textures,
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

const CLEARCOAT: &str = "KHR_materials_clearcoat";
const TRANSMISSION: &str = "KHR_materials_transmission";
const IOR: &str = "KHR_materials_ior";

// f32 に丸めてから判定すると、範囲外の値が 0 や 1 になって通ってしまう。
fn optical_factor(ext: Option<&Value>, key: &str, default: f64, valid: impl Fn(f64) -> bool) -> Result<Option<f32>, GeomError> {
    let Some(ext) = ext else { return Ok(None) };
    let invalid = || bad(format!("GLB の {key} が不正です"));
    let v = match ext.as_object().ok_or_else(invalid)?.get(key) {
        Some(value) => value.as_f64().ok_or_else(invalid)?,
        None => default,
    };
    if !valid(v) || !(v as f32).is_finite() || (v != 0.0 && v as f32 == 0.0) {
        return Err(invalid());
    }
    Ok(Some(v as f32))
}

/// 使える画像と、使えなかった理由。画像が壊れていても、形状は読めるようにする。
fn read_images(doc: &gltf::Document, blob: &[u8]) -> (HashMap<usize, Arc<Image>>, Vec<String>) {
    let (mut out, mut lost, mut left) = (HashMap::new(), Vec::new(), MAX_PIXEL_BYTES);
    for i in doc.images() {
        let got = match i.source() {
            // 範囲は呼び出し元で確かめてある
            gltf::image::Source::View { view, .. } => Image::decode(&blob[view.offset()..view.offset() + view.length()], left),
            gltf::image::Source::Uri { .. } => Err(unsupported("data URI の画像には未対応です")),
        };
        match got {
            Ok(img) => {
                left -= img.rgba.len() as u64;
                out.insert(i.index(), Arc::new(img));
            }
            Err(e) => lost.push(format!("テクスチャ画像 {} を使いません: {}", i.index(), e.message)),
        }
    }
    (out, lost)
}

fn read_textures(m: &gltf::Material, images: &HashMap<usize, Arc<Image>>) -> Textures {
    let make = |t: gltf::Texture, set: u32, strength: f32| -> Option<Texture> {
        let wrap = |w| match w {
            gltf::texture::WrappingMode::Repeat => Wrap::Repeat,
            gltf::texture::WrappingMode::ClampToEdge => Wrap::Clamp,
            gltf::texture::WrappingMode::MirroredRepeat => Wrap::Mirror,
        };
        let s = t.sampler();
        Some(Texture {
            image: images.get(&t.source().index())?.clone(),
            uv1: set == 1,
            wrap: [wrap(s.wrap_s()), wrap(s.wrap_t())],
            strength,
        })
    };
    let info = |i: Option<gltf::texture::Info>| i.and_then(|i| make(i.texture(), i.tex_coord(), 1.0));
    let pbr = m.pbr_metallic_roughness();
    Textures {
        base_color: info(pbr.base_color_texture()),
        metallic_roughness: info(pbr.metallic_roughness_texture()),
        normal: m.normal_texture().and_then(|n| make(n.texture(), n.tex_coord(), n.scale())),
        occlusion: m.occlusion_texture().and_then(|o| make(o.texture(), o.tex_coord(), o.strength())),
        emissive: info(m.emissive_texture()),
    }
}

/// 書き出すカメラ。ノードの -Z を向く (glTF 2.0)。
#[derive(Debug, Clone, PartialEq)]
pub struct ExportCamera {
    pub name: String,
    pub transform: Transform,
    pub yfov: f32,
    pub znear: f32,
}

/// 書き出す 1 つのノード。`parent` は同じ配列の番号。
pub struct ExportNode<'a> {
    pub name: String,
    pub parent: Option<usize>,
    pub transform: Transform,
    pub model: Option<&'a Model>,
}

pub fn write(nodes: &[ExportNode]) -> Result<Vec<u8>, GeomError> {
    write_with(nodes, &[])
}

/// 同じモデルを指すノードは、メッシュを 1 つだけ書いて共有する。
pub fn write_with(nodes: &[ExportNode], cameras: &[ExportCamera]) -> Result<Vec<u8>, GeomError> {
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut meshes, mut materials) = (vec![], vec![], vec![], Vec::<Value>::new());
    let mut out_nodes: Vec<Value> = Vec::new();
    let (mut images, mut samplers, mut textures) = (Vec::<Value>::new(), Vec::<Value>::new(), Vec::<Value>::new());
    let (mut image_ids, mut mesh_ids) = (HashMap::<*const Image, usize>::new(), HashMap::<*const Model, usize>::new());
    let mut used = [false; 3];
    let mut push = |bytes: Vec<u8>, target: u32, mut acc: Value| -> usize {
        views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len()}));
        if target != 0 {
            views.last_mut().expect("pushed")["target"] = json!(target);
        }
        bin.extend(bytes);
        bin.resize(bin.len().next_multiple_of(4), 0);
        if target == 0 {
            return views.len() - 1;
        }
        acc["bufferView"] = json!(views.len() - 1);
        accessors.push(acc);
        accessors.len() - 1
    };
    for n in nodes {
        n.transform.check()?;
        let mut v = json!({"name": n.name, "translation": n.transform.translation,
            "rotation": n.transform.quat().to_array(), "scale": n.transform.scale});
        if let Some(i) = n.model.and_then(|m| mesh_ids.get(&std::ptr::from_ref(m))) {
            v["mesh"] = json!(i);
        } else if let Some(model) = n.model {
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
                let uv1 = (m.uvs1.len() == n).then(|| {
                    push(
                        m.uvs1.iter().flatten().flat_map(|v| v.to_le_bytes()).collect(),
                        34962,
                        json!({"componentType": 5126, "count": n, "type": "VEC2"}),
                    )
                });
                let mut mat = json!({"name": p.material.name, "doubleSided": p.material.double_sided,
                    "emissiveFactor": p.material.emissive.map(|v| v.min(1.0)),
                    "pbrMetallicRoughness": {"baseColorFactor": p.material.base_color, "metallicFactor": p.material.metallic, "roughnessFactor": p.material.roughness}});
                match p.material.alpha_mode {
                    AlphaMode::Opaque => {}
                    AlphaMode::Mask => (mat["alphaMode"], mat["alphaCutoff"]) = (json!("MASK"), json!(0.5)),
                    AlphaMode::Blend => mat["alphaMode"] = json!("BLEND"),
                }
                if p.material.clearcoat > 0.0 {
                    used[0] = true;
                    mat["extensions"][CLEARCOAT] =
                        json!({"clearcoatFactor": p.material.clearcoat, "clearcoatRoughnessFactor": p.material.clearcoat_roughness});
                }
                p.material.check_optics()?;
                if let Some(t) = p.material.transmission {
                    used[1] = true;
                    mat["extensions"][TRANSMISSION] = json!({"transmissionFactor": t});
                }
                if let Some(ior) = p.material.ior {
                    used[2] = true;
                    mat["extensions"][IOR] = json!({"ior": ior});
                }
                let mut texture = |t: &Texture| -> Result<Value, GeomError> {
                    let source = match image_ids.get(&Arc::as_ptr(&t.image)) {
                        Some(i) => *i,
                        None => {
                            let (mime, bytes) = t.image.encode()?;
                            images.push(json!({"mimeType": mime, "bufferView": push(bytes, 0, Value::Null)}));
                            image_ids.insert(Arc::as_ptr(&t.image), images.len() - 1);
                            images.len() - 1
                        }
                    };
                    let wrap = |w| match w {
                        Wrap::Repeat => 10497,
                        Wrap::Clamp => 33071,
                        Wrap::Mirror => 33648,
                    };
                    let s = index_of(
                        &mut samplers,
                        json!({"magFilter": 9729, "minFilter": 9987, "wrapS": wrap(t.wrap[0]), "wrapT": wrap(t.wrap[1])}),
                    );
                    let i = index_of(&mut textures, json!({"source": source, "sampler": s}));
                    Ok(json!({"index": i, "texCoord": u32::from(t.uv1)}))
                };
                let set = &p.textures;
                if let Some(t) = &set.base_color {
                    mat["pbrMetallicRoughness"]["baseColorTexture"] = texture(t)?;
                }
                if let Some(t) = &set.metallic_roughness {
                    mat["pbrMetallicRoughness"]["metallicRoughnessTexture"] = texture(t)?;
                }
                if let Some(t) = &set.normal {
                    mat["normalTexture"] = texture(t)?;
                    mat["normalTexture"]["scale"] = json!(t.strength);
                }
                if let Some(t) = &set.occlusion {
                    mat["occlusionTexture"] = texture(t)?;
                    mat["occlusionTexture"]["strength"] = json!(t.strength);
                }
                if let Some(t) = &set.emissive {
                    mat["emissiveTexture"] = texture(t)?;
                }
                let mi = materials.iter().position(|x| *x == mat).unwrap_or_else(|| {
                    materials.push(mat);
                    materials.len() - 1
                });
                let mut prim =
                    json!({"attributes": {"POSITION": pos, "NORMAL": nor, "TEXCOORD_0": uv}, "indices": idx, "material": mi, "mode": 4});
                if let Some(u) = uv1 {
                    prim["attributes"]["TEXCOORD_1"] = json!(u);
                }
                prims.push(prim);
            }
            meshes.push(json!({"name": n.name, "primitives": prims}));
            v["mesh"] = json!(meshes.len() - 1);
            mesh_ids.insert(model, meshes.len() - 1);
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
    let mut views_of_cameras = Vec::new();
    for c in cameras {
        c.transform.check()?;
        views_of_cameras.push(json!({"name": c.name, "type": "perspective", "perspective": {"yfov": c.yfov, "znear": c.znear}}));
        roots.push(out_nodes.len());
        out_nodes.push(json!({"name": c.name, "camera": views_of_cameras.len() - 1, "translation": c.transform.translation, "rotation": c.transform.quat().to_array()}));
    }
    let mut doc = json!({
        "asset": {"version": "2.0", "generator": concat!("kai ", env!("CARGO_PKG_VERSION"))},
        "scene": 0, "scenes": [{"nodes": roots}], "nodes": out_nodes, "meshes": meshes, "materials": materials,
        "accessors": accessors, "bufferViews": views, "buffers": [{"byteLength": bin.len()}],
    });
    for (k, v) in [("images", images), ("samplers", samplers), ("textures", textures), ("cameras", views_of_cameras)] {
        // glTF では空の配列を書けない
        if !v.is_empty() {
            doc[k] = json!(v);
        }
    }
    let extensions: Vec<_> = [CLEARCOAT, TRANSMISSION, IOR].into_iter().zip(used).filter_map(|(name, yes)| yes.then_some(name)).collect();
    if !extensions.is_empty() {
        doc["extensionsUsed"] = json!(extensions);
    }
    let mut text = serde_json::to_vec(&doc).expect("json");
    text.resize(text.len().next_multiple_of(4), b' ');
    let total = text
        .len()
        .checked_add(bin.len())
        .and_then(|n| n.checked_add(28))
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| limit("GLB の全体の長さを 32 ビットで表せません。分けて書き出してください"))?;
    let mut out = Vec::with_capacity(total as usize);
    out.extend(b"glTF");
    for v in [2u32, total, text.len() as u32, 0x4E4F_534A] {
        out.extend(v.to_le_bytes());
    }
    out.extend(text);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(0x004E_4942u32.to_le_bytes());
    out.extend(bin);
    Ok(out)
}

fn index_of(list: &mut Vec<Value>, v: Value) -> usize {
    list.iter().position(|x| *x == v).unwrap_or_else(|| {
        list.push(v);
        list.len() - 1
    })
}
