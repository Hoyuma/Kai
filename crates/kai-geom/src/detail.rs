//! 部品、材質、面の向きで絞り込んだ表面の追加形状 (ADR 0034)。
use crate::noise::{fbm, hash, unit};
use crate::{GeomError, Image, Material, Mesh, Model, Part, Texture, Textures};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

pub const MAX_COUNT: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Scale,
    Tile,
    Stone,
    Grass,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Proxy,
    Preview,
    Film,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rule {
    pub kind: Kind,
    pub quality: Quality,
    pub seed: u32,
    pub spacing_m: f32,
    pub direction: [f32; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal: Option<[f32; 3]>,
    pub min_dot: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds_m: Option<[[f32; 3]; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<[f32; 3]>,
    pub variation: f32,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            kind: Kind::Scale,
            quality: Quality::Preview,
            seed: 0,
            spacing_m: 0.1,
            direction: [0., 0., -1.],
            normal: None,
            min_dot: 0.5,
            part: None,
            material: None,
            bounds_m: None,
            color: None,
            variation: 0.5,
        }
    }
}

fn bad(reason: &str) -> GeomError {
    GeomError::new("invalid_argument", reason)
}
fn limit() -> GeomError {
    GeomError::new(
        "limit_exceeded",
        "表面の候補が多すぎます。部品や範囲を絞るか、間隔を広げてください (三角形 100 万、候補 200 万、配置 2 万まで)",
    )
}

impl Rule {
    pub fn check(&self) -> Result<(), GeomError> {
        let valid_axis = |a: [f32; 3]| Vec3::from(a).try_normalize().is_some();
        if !(0.002..=100.).contains(&self.spacing_m)
            || !(0.0..=1.).contains(&self.variation)
            || !(-1.0..=1.).contains(&self.min_dot)
            || !valid_axis(self.direction)
            || self.normal.is_some_and(|n| !valid_axis(n))
            || self.color.is_some_and(|c| c.iter().any(|v| !(0.0..=1.).contains(v)))
            || self.bounds_m.is_some_and(|[lo, hi]| {
                (0..3).any(|i| !lo[i].is_finite() || !hi[i].is_finite() || lo[i].abs().max(hi[i].abs()) > 1_000_000. || lo[i] > hi[i])
            })
        {
            return Err(bad(
                "間隔は 0.002〜100 m、変化量と色は 0〜1、内積は −1〜1、方向・法線はゼロ以外、範囲は最小・最大の順で指定してください",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Site {
    part: usize,
    p: Vec3,
    n: Vec3,
    along: Vec3,
    salt: u32,
}

fn tangent(n: Vec3, axis: Vec3) -> Vec3 {
    let projected = axis - n * axis.dot(n);
    if projected.length_squared() > 1e-6 {
        projected.normalize()
    } else if n.y.abs() < 0.9 {
        n.cross(Vec3::Y).normalize()
    } else {
        n.cross(Vec3::X).normalize()
    }
}

/// 格子を三角形ごとにリセットしない。平面の分割数に関わらず同じ位置に置く。
fn sites(model: &Model, rule: &Rule) -> Result<Vec<Site>, GeomError> {
    rule.check()?;
    let direction = Vec3::from(rule.direction).normalize();
    let mask = rule.normal.map(|a| Vec3::from(a).normalize());
    let step = rule.spacing_m;
    let row = step
        * match rule.kind {
            Kind::Stone => 0.5,
            Kind::Scale => 0.8,
            _ => 1.,
        };
    let bounds = rule.bounds_m.map(|[lo, hi]| (Vec3::from(lo), Vec3::from(hi)));
    let mut remaining = 2_000_000u64;
    let mut triangles = 1_000_000usize;
    let mut used = HashSet::new();
    let mut out = Vec::new();
    for (part, src) in model.parts.iter().enumerate() {
        if rule.part.as_ref().is_some_and(|s| s != &src.name && s != src.object_name())
            || rule.material.as_ref().is_some_and(|s| s != &src.material.name)
        {
            continue;
        }
        let m = &src.mesh;
        triangles = triangles.checked_sub(m.triangle_count()).ok_or_else(limit)?;
        for t in m.indices.as_chunks::<3>().0 {
            let idx = t.map(|i| i as usize);
            if idx.iter().any(|i| *i >= m.positions.len()) {
                return Err(bad("元の面が範囲外の頂点を指しています"));
            }
            let pos = idx.map(|i| Vec3::from(m.positions[i]));
            let [a, b, c] = pos;
            if pos.iter().any(|v| !v.is_finite() || v.abs().max_element() / row > 1_000_000.) {
                return Err(bad("間隔に対して座標が大きすぎます。形状を原点に近づけてください"));
            }
            let Some(face) = (b - a).cross(c - a).try_normalize() else { continue };
            let axis = face.abs().max_position();
            let projection = [Vec3::X, Vec3::Y, Vec3::Z][axis] * face[axis].signum();
            let along = tangent(projection, direction);
            let across = along.cross(projection);
            let project = |v: Vec3| Vec2::new(v.dot(across) / step, v.dot(along) / row);
            let [a2, b2, c2] = pos.map(project);
            let mut low = a2.min(b2).min(c2);
            let mut high = a2.max(b2).max(c2);
            if let Some((lo, hi)) = bounds {
                if a.min(b).min(c).cmpgt(hi).any() || a.max(b).max(c).cmplt(lo).any() {
                    continue;
                }
                let center = project((hi + lo) * 0.5);
                let extent = (hi - lo) * 0.5;
                let span = Vec2::new(extent.dot(across.abs()) / step, extent.dot(along.abs()) / row);
                low = low.max(center - span);
                high = high.min(center + span);
            }
            if low.cmpgt(high).any() {
                continue;
            }
            let denom = (b2 - a2).perp_dot(c2 - a2);
            if denom.abs() < 1e-12 {
                continue;
            }
            let (x0, y0) = (low.x.floor() as i32, low.y.floor() as i32);
            let (x1, y1) = (high.x.floor() as i32, high.y.floor() as i32);
            remaining = remaining.checked_sub((x1 - x0 + 1) as u64 * (y1 - y0 + 1) as u64).ok_or_else(limit)?;
            for j in y0..=y1 {
                for i in x0..=x1 {
                    let salt = hash(rule.seed ^ hash(i as u32) ^ hash(j as u32).rotate_left(16) ^ ((axis as u32) << 28));
                    let mut uv = Vec2::new(i as f32 + if j & 1 == 0 { 0.25 } else { 0.75 }, j as f32 + 0.5);
                    if rule.kind == Kind::Grass {
                        uv = Vec2::new(i as f32, j as f32) + Vec2::splat(0.1) + Vec2::new(unit(salt), unit(hash(salt))) * 0.8;
                    }
                    let v = (uv - a2).perp_dot(c2 - a2) / denom;
                    let w = (b2 - a2).perp_dot(uv - a2) / denom;
                    let u = 1. - v - w;
                    if u.min(v).min(w) < -1e-6 {
                        continue;
                    }
                    let p = a * u + b * v + c * w;
                    if bounds.is_some_and(|(lo, hi)| p.cmplt(lo).any() || p.cmpgt(hi).any()) {
                        continue;
                    }
                    // 辺を共有する両側の面で同じ格子点を拾ったときは片方だけ。
                    let key = (axis, i, j, (p[axis] / step * 128.).round() as i32, face[axis].is_sign_positive());
                    let [na, nb, nc] = idx.map(|k| m.normals.get(k).copied().map_or(face, Vec3::from));
                    let n = (na * u + nb * v + nc * w).try_normalize().filter(|n| n.dot(face) > 0.1).unwrap_or(face);
                    if mask.is_some_and(|d| n.dot(d) < rule.min_dot) || !used.insert(key) {
                        continue;
                    }
                    if out.len() == MAX_COUNT {
                        return Err(limit());
                    }
                    out.push(Site { part, p, n, along: tangent(n, direction), salt });
                }
            }
        }
    }
    if out.is_empty() {
        return Err(bad("条件に合う配置がありません。部品名、材質名、間隔と向きを確認してください"));
    }
    Ok(out)
}

/// 1 個ずつ画像を作らず、同じ細部規則で作った部品全体で共有する。
fn surface(rule: &Rule) -> Textures {
    if rule.variation == 0. || rule.quality == Quality::Proxy {
        return Textures::default();
    }
    let side = if rule.quality == Quality::Film { 128usize } else { 32 };
    let mut heights = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let (u, v) = (x as f32 / side as f32, y as f32 / side as f32);
            let pattern = match rule.kind {
                Kind::Scale => fbm(rule.seed, u * 16., v * 4., 4, 0.55, 4),
                Kind::Grass => fbm(rule.seed, u * 8., v * 2., 3, 0.5, 2),
                _ => fbm(rule.seed, u * 4., v * 4., 5, 0.62, 4),
            };
            heights.push(pattern * rule.variation);
        }
    }
    let mut normal = Vec::new();
    let mut surface = Vec::new();
    let mut color = Vec::new();
    for y in 0..side {
        for x in 0..side {
            let at = |i: usize, j: usize| heights[(j % side) * side + i % side];
            let dx = at(x + 1, y) - at(x + side - 1, y);
            let dy = at(x, y + 1) - at(x, y + side - 1);
            let n = Vec3::new(-dx, -dy, 96. / side as f32).normalize();
            normal.extend(n.to_array().map(|v| (127.5 + 127.5 * v).round() as u8));
            normal.push(255);
            let h = at(x, y);
            surface.extend([255, (255. - 140. * h.abs()) as u8, 255, 255]);
            let tone = (255. - 72. * h.abs()) as u8;
            color.extend([tone, tone, tone, 255]);
        }
    }
    let map = |px| Some(Texture::new(Arc::new(Image::new(side as u32, side as u32, px))));
    Textures { normal: map(normal), metallic_roughness: map(surface), base_color: map(color), ..Default::default() }
}

fn vertex(m: &mut Mesh, p: Vec3, uv: [f32; 2]) -> u32 {
    let i = m.positions.len() as u32;
    m.positions.push(p.to_array());
    m.uvs.push(uv);
    i
}

fn blade(m: &mut Mesh, site: Site, rule: &Rule) {
    let mut rng = crate::noise::Rng::new(site.salt);
    let [c, s] = rng.circle();
    let x = site.along * c + site.n.cross(site.along) * s;
    let z = site.n.cross(x);
    let height = rule.spacing_m * (1.8 + rule.variation * rng.range(-0.85, 1.1));
    let steps = match rule.quality {
        Quality::Proxy => 1,
        Quality::Preview => 3,
        Quality::Film => 6,
    };
    for i in 0..=steps {
        let v = i as f32 / steps as f32;
        let p = site.p + height * (site.n * (v - 0.04) + z * 0.44 * v * v);
        let edge = x * height * 0.027 * (1. - 0.95 * v * v);
        let k = vertex(m, p - edge, [0., v]);
        vertex(m, p + edge, [1., v]);
        if i > 0 {
            m.indices.extend([k - 2, k - 1, k, k, k - 1, k + 1]);
        }
    }
}

/// 曲面に重ねる一片。輪郭と表面の面取りを分け、粗い段でも根元は動かさない。
fn plate(m: &mut Mesh, site: Site, rule: &Rule) {
    const SCALE: [[f32; 2]; 8] =
        [[0., -0.58], [0.41, -0.42], [0.59, -0.12], [0.48, 0.35], [0., 0.87], [-0.48, 0.35], [-0.59, -0.12], [-0.41, -0.42]];
    const BLOCK: [[f32; 2]; 8] =
        [[-0.44, -0.5], [0.44, -0.5], [0.5, -0.42], [0.5, 0.42], [0.44, 0.5], [-0.44, 0.5], [-0.5, 0.42], [-0.5, -0.42]];
    let mut rng = crate::noise::Rng::new(site.salt);
    let (width, length, rise, slope) = match rule.kind {
        Kind::Scale => (1. + rule.variation * rng.range(-0.09, 0.09), 1., 0.17, 0.13),
        Kind::Stone => (0.985, 0.475, 0.073, 0.),
        Kind::Tile => (0.99, 1.12, 0.095, 0.084),
        Kind::Grass => unreachable!(),
    };
    let rise = rise * (1. + rule.variation * rng.range(-0.26, 0.26));
    let x = site.along.cross(site.n);
    let pos = |u: f32, v: f32, h: f32| site.p + rule.spacing_m * (x * u * width + site.along * v * length + site.n * h);
    let center = vertex(m, pos(0., 0., rise), [0.5, 0.5]);
    let mut shape = if rule.kind == Kind::Scale { SCALE } else { BLOCK };
    if rule.kind == Kind::Stone {
        for corner in &mut shape {
            corner[0] *= 1. - rule.variation * rng.unit() * 0.06;
            corner[1] *= 1. - rule.variation * rng.unit() * 0.1;
        }
    }
    let rings: &[(f32, f32)] = match rule.quality {
        Quality::Proxy => &[(1., 0.35)],
        Quality::Preview => &[(0.93, 0.81), (1., -0.15)],
        Quality::Film => &[(0.58, 0.98), (0.92, 0.80), (1., 0.48), (0.98, -0.28)],
    };
    let stride = if rule.quality == Quality::Proxy { 2 } else { 1 };
    let n = (shape.len() / stride) as u32;
    for (r, &(scale, h)) in rings.iter().enumerate() {
        let start = m.positions.len() as u32;
        for [u, v] in shape.iter().step_by(stride) {
            let (u, v) = (u * scale, v * scale);
            let relief = if h < 0. { h * rise } else { (h * rise + slope * v).max(0.005) };
            vertex(m, pos(u, v, relief), [0.5 + u * 0.7, 0.45 + v * 0.6]);
        }
        for i in 0..n {
            let (a, b) = (start + i, start + (i + 1) % n);
            if r == 0 {
                m.indices.extend([center, a, b]);
            } else {
                m.indices.extend([a - n, a, b, a - n, b, b - n]);
            }
        }
    }
}

/// 元の形を含まない、同じモデル空間の追加部品。色調ごとに形状と描画をまとめる。
pub fn generate(model: &Model, rule: &Rule) -> Result<(Model, usize), GeomError> {
    let sites = sites(model, rule)?;
    let maps = surface(rule);
    let mut groups = BTreeMap::<([u32; 3], u8), Mesh>::new();
    for &site in &sites {
        let src = &model.parts[site.part].material;
        let [r, g, b, _] = src.base_color;
        let base = rule.color.unwrap_or(if rule.kind == Kind::Grass { [0.055, 0.17, 0.035] } else { [r, g, b] });
        let xyz = site.p / (rule.spacing_m * 7.);
        let patina = fbm(rule.seed, xyz.x + 0.71 * xyz.y, xyz.z - 0.53 * xyz.y, 3, 0.55, 0);
        let tint = ((0.5 + 0.42 * patina + 0.52 * (unit(site.salt) - 0.5)) * 8.).clamp(0., 7.) as u8;
        let key = (base.map(f32::to_bits), if rule.variation == 0. { 4 } else { tint });
        let mesh = groups.entry(key).or_default();
        if rule.kind == Kind::Grass {
            blade(mesh, site, rule)
        } else {
            plate(mesh, site, rule)
        }
        if groups.len() > 128 {
            return Err(GeomError::new("limit_exceeded", "色の種類が多すぎます。追加する部分の色か元の材質名を指定してください"));
        }
    }
    let mut parts = Vec::new();
    for ((base, tint), mut mesh) in groups {
        mesh.compute_normals();
        let variation = (f32::from(tint) - 4.) * rule.variation;
        let [r, g, b] = base.map(|x| (f32::from_bits(x) * (1. + 0.105 * variation)).clamp(0., 1.));
        let (label, roughness) = match rule.kind {
            Kind::Scale => ("鱗", 0.37),
            Kind::Tile => ("瓦", 0.68),
            Kind::Stone => ("石", 0.88),
            Kind::Grass => ("草", 0.83),
        };
        let name = format!("{} {}", label, parts.len() + 1);
        let material = Material {
            name: name.clone(),
            base_color: [r, g, b, 1.],
            roughness: (roughness - variation * 0.025).clamp(0., 1.),
            double_sided: true,
            ..Default::default()
        };
        material.check()?;
        parts.push(Part { name, parent: None, object: None, mesh, material, textures: maps.clone() });
    }
    Ok((Model { parts, warnings: vec![] }, sites.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CheckStatus, Primitive, measure, overall, validate};

    fn make(p: Primitive) -> Model {
        Model { parts: p.parts(&Material::default()).unwrap(), warnings: vec![] }
    }

    #[test]
    fn masks_and_detail_levels_keep_the_same_centers_on_a_curve() {
        let m = make(Primitive::Sphere { radius: 1., segments: 24 });
        let mut rule = Rule { seed: 73, spacing_m: 0.14, normal: Some([1., 0., 0.]), min_dot: 0.4, ..Rule::default() };
        let anchors = sites(&m, &rule).unwrap();
        assert!(anchors.len() > 70);
        for a in &anchors {
            assert!(a.n.x >= 0.4 && a.n.dot(a.along).abs() < 1e-5);
            assert!(a.p.dot(a.n) > 0.95 && a.p.length() < 1.001);
        }
        let mut previous = 0;
        for q in [Quality::Proxy, Quality::Preview, Quality::Film] {
            rule.quality = q;
            assert_eq!(anchors, sites(&m, &rule).unwrap());
            let (detail, count) = generate(&m, &rule).unwrap();
            assert_eq!(count, anchors.len());
            let measured = measure(&detail);
            assert_eq!(overall(&validate(&measured)), CheckStatus::Pass);
            assert!(measured.triangles > previous);
            previous = measured.triangles;
            for part in &detail.parts {
                assert_eq!(part.textures.is_empty(), q == Quality::Proxy);
                assert!(part.mesh.normals.iter().all(|&n| Vec3::from(n).is_normalized()));
            }
        }
    }

    #[test]
    fn surface_motif_is_repeatable_and_respects_bounds_and_materials() {
        let m = make(Primitive::Plane { size: [300., 300.] });
        let mut rule = Rule {
            bounds_m: Some([[-1., -1., -1.], [1., 1., 1.]]),
            spacing_m: 0.2,
            part: Some("平面".into()),
            material: Some("標準".into()),
            ..Rule::default()
        };
        for kind in [Kind::Grass, Kind::Tile, Kind::Scale, Kind::Stone] {
            rule.kind = kind;
            let first = generate(&m, &rule).unwrap();
            assert_eq!(first, generate(&m, &rule).unwrap());
            assert_eq!(
                first.1,
                match kind {
                    Kind::Stone => 200,
                    Kind::Scale => 120,
                    _ => 100,
                }
            );
            assert_eq!(overall(&validate(&measure(&first.0))), CheckStatus::Pass);
            rule.seed += 1;
            assert_ne!(first.0, generate(&m, &rule).unwrap().0);
        }
        rule.material = Some("未使用".into());
        assert!(generate(&m, &rule).is_err());
    }

    #[test]
    fn excessive_or_invalid_surface_rules_fail_explicitly() {
        let m = make(Primitive::Plane { size: [80., 80.] });
        for spacing_m in [0.002, 0.1] {
            let r = Rule { spacing_m, ..Rule::default() };
            assert_eq!(generate(&m, &r).unwrap_err().code, "limit_exceeded");
        }
        for bad in [
            Rule { normal: Some([0.; 3]), ..Rule::default() },
            Rule { variation: f32::NAN, ..Rule::default() },
            Rule { bounds_m: Some([[1.; 3], [0.; 3]]), ..Rule::default() },
            Rule { direction: [0.; 3], ..Rule::default() },
        ] {
            assert_eq!(generate(&m, &bad).unwrap_err().code, "invalid_argument");
        }
    }
}
