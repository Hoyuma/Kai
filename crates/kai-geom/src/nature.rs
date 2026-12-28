//! 木と岩。寸法と seed から作る、環境用のモデル。

use crate::noise::{fbm, perlin, smoothstep};
use crate::terrain::stream;
use crate::texture::{Image, Texture, Textures, srgb8};
use crate::{AlphaMode, Material, Mesh, Part};
use glam::{Vec2, Vec3};
use std::sync::Arc;

fn part(name: &str, mesh: Mesh, material: Material, textures: Textures) -> Part {
    Part { name: name.into(), parent: None, object: None, mesh, material, textures }
}

fn snow_material() -> Material {
    Material { name: "雪".into(), base_color: [0.86, 0.88, 0.91, 1.0], roughness: 0.75, ..Default::default() }
}

/// 針葉樹。根元が原点の高さで、`height` は先端までの高さ。
pub fn conifer(height: f32, seed: u32, snow: f32) -> Vec<Part> {
    grow(height, seed, snow, 26, 7, 3)
}

/// 遠くから見るための粗い形。段と枝を減らし、その分だけ枝を広げて、覆う面積を保つ。
pub fn conifer_far(height: f32, seed: u32, snow: f32) -> Vec<Part> {
    grow(height, seed, snow, 12, 5, 1)
}

fn grow(height: f32, seed: u32, snow: f32, layers: u32, branches: u32, steps: u32) -> Vec<Part> {
    let mut rng = stream(seed, 21);
    let mut trunk = Mesh::default();
    let radius = height * 0.013;
    const SIDES: u32 = 7;
    for (y, r) in [(0.0, 1.35), (0.04, 1.0), (0.5, 0.6), (0.97, 0.08)] {
        for i in 0..=SIDES {
            let a = i as f32 / SIDES as f32 * std::f32::consts::TAU;
            trunk.positions.push([a.cos() * radius * r, y * height, -a.sin() * radius * r]);
            trunk.uvs.push([i as f32 / SIDES as f32, y * 8.0]);
        }
    }
    for j in 0..3 {
        for i in 0..SIDES {
            let a = j * (SIDES + 1) + i;
            let b = a + SIDES + 1;
            trunk.indices.extend([a, a + 1, b + 1, a, b + 1, b]);
        }
    }
    trunk.compute_normals();
    let mut leaves = Mesh::default();
    let mut caps = Mesh::default();
    for k in 0..layers {
        // 上ほど段の間隔を詰める
        let t = k as f32 / (layers - 1) as f32;
        let y = height * (0.17 + 0.80 * (t * (1.25 - 0.25 * t)));
        let reach = height * 0.21 * (1.0 - t).powf(0.85) + height * 0.012;
        let count = if t < 0.75 { branches } else { branches.min(5) };
        let turn = rng.unit() * std::f32::consts::TAU;
        for b in 0..count {
            let a = turn + (b as f32 + rng.range(-0.25, 0.25)) / count as f32 * std::f32::consts::TAU;
            let len = reach * rng.range(0.78, 1.12);
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let side = Vec3::new(-a.sin(), 0.0, a.cos());
            // 下の枝ほど雪の重みで垂れる
            let droop = 0.28 + 0.38 * (1.0 - t) + 0.22 * snow + rng.range(-0.08, 0.08);
            let half = len * 0.42 * (7.0 / branches as f32);
            let base = Vec3::Y * (y + rng.range(-0.01, 0.01) * height);
            let spine = |s: f32| base + out * len * s - Vec3::Y * len * droop * (s * s * 0.75 + s * 0.25);
            for (mesh, lift, wide) in [(&mut leaves, 0.0, 1.0), (&mut caps, 0.02 * len + 0.012, 0.60)] {
                if wide < 1.0 && (snow <= 0.0 || rng.unit() > 0.35 + 0.65 * snow) {
                    continue;
                }
                let first = mesh.positions.len() as u32;
                for i in 0..=steps {
                    let s = i as f32 / steps as f32;
                    let p = spine(s) + Vec3::Y * lift;
                    // 断面を山形にして、横から見ても厚みを出す
                    for (e, u) in [(-1.0, 0.0), (0.0, 0.5), (1.0, 1.0f32)] {
                        let q = p + side * e * half * wide - Vec3::Y * f32::abs(e) * half * 0.42 * wide;
                        mesh.positions.push(q.to_array());
                        mesh.uvs.push([u, 1.0 - s]);
                        // 房の外側を向く法線。枝ごとの板に見えるのを防ぐ
                        mesh.normals.push((out * 0.55 + Vec3::Y * 0.75 + side * e * 0.35).normalize().to_array());
                    }
                }
                for i in 0..steps {
                    for e in 0..2 {
                        let a = first + i * 3 + e;
                        mesh.indices.extend([a, a + 1, a + 4, a, a + 4, a + 3]);
                    }
                }
            }
        }
    }
    let green = Material {
        name: "針葉".into(),
        base_color: [1.0; 4],
        roughness: 0.8,
        double_sided: true,
        alpha_mode: AlphaMode::Mask,
        ..Default::default()
    };
    let bark = Material { name: "樹皮".into(), base_color: [0.075, 0.055, 0.042, 1.0], roughness: 0.95, ..Default::default() };
    let mut out = vec![
        part("幹", trunk, bark, Textures::default()),
        part("葉", leaves, green, Textures { base_color: Some(Texture::clamped(Arc::new(frond(seed, false)))), ..Default::default() }),
    ];
    if !caps.indices.is_empty() {
        let m =
            Material { name: "枝の雪".into(), double_sided: true, alpha_mode: AlphaMode::Mask, base_color: [1.0; 4], ..snow_material() };
        out.push(part(
            "枝の雪",
            caps,
            m,
            Textures { base_color: Some(Texture::clamped(Arc::new(frond(seed, true)))), ..Default::default() },
        ));
    }
    out
}

/// 枝 1 本の絵。下が付け根で、左右に小枝と針葉が出る。`snow` なら、枝に積もった雪の形。
fn frond(seed: u32, snow: bool) -> Image {
    const N: usize = 256;
    let mut alpha = vec![0.0f32; N * N];
    let mut tone = vec![0.0f32; N * N];
    let mut line = |a: Vec2, b: Vec2, width: f32, shade: f32| {
        let (lo, hi) = (a.min(b) - width - 1.0, a.max(b) + width + 1.0);
        for y in lo.y.max(0.0) as usize..=(hi.y.min(N as f32 - 1.0)) as usize {
            for x in lo.x.max(0.0) as usize..=(hi.x.min(N as f32 - 1.0)) as usize {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1.0e-6)).clamp(0.0, 1.0);
                let v = 1.0 - smoothstep(width - 0.5, width + 0.5, p.distance(a + (b - a) * t));
                let at = y * N + x;
                if v > alpha[at] {
                    alpha[at] = v;
                    tone[at] = shade;
                }
            }
        }
    };
    let mut rng = stream(seed, if snow { 33 } else { 31 });
    let n = N as f32;
    let mid = n * 0.5;
    line(Vec2::new(mid, n), Vec2::new(mid, n * 0.03), if snow { 9.0 } else { 2.5 }, 0.2);
    for k in 0..26 {
        let s = k as f32 / 26.0;
        let y = n * (0.97 - 0.92 * s);
        // 付け根から少し先で最も広い
        let wide = n * 0.47 * (1.0 - s).powf(0.7) * smoothstep(-0.12, 0.22, s);
        for e in [-1.0, 1.0] {
            let end = Vec2::new(mid + e * wide * rng.range(0.82, 1.0), y - wide * rng.range(0.45, 0.65));
            let from = Vec2::new(mid, y);
            if snow {
                line(from, from.lerp(end, rng.range(0.55, 0.95)), rng.range(4.0, 7.5), 0.5);
                continue;
            }
            line(from, end, 1.6, 0.35);
            let count = (from.distance(end) / 4.0) as usize;
            for i in 1..=count {
                let p = from.lerp(end, i as f32 / count as f32);
                let d = (end - from).normalize_or(Vec2::X);
                for g in [-1.0, 1.0] {
                    let q = p + (d * 0.75 + Vec2::new(-d.y, d.x) * g) * rng.range(6.0, 10.0);
                    line(p, q, 1.25, rng.unit());
                }
            }
        }
    }
    let mut rgba = Vec::with_capacity(N * N * 4);
    for (a, t) in alpha.iter().zip(&tone) {
        // 透けている所にも葉の色を入れ、縮小したときに縁が黒ずむのを防ぐ
        let c = if snow { Vec3::new(0.86, 0.88, 0.91) } else { Vec3::new(0.022, 0.050, 0.026).lerp(Vec3::new(0.055, 0.105, 0.045), *t) };
        rgba.extend(srgb8(c.to_array()));
        rgba.push((a * 255.0) as u8);
    }
    Image::new(N as u32, N as u32, rgba)
}

/// 岩。原点は中心で、外形はおよそ `size`。上を向いた面に雪を載せる。
pub fn rock(size: [f32; 3], seed: u32, snow: f32) -> Vec<Part> {
    const N: u32 = 20;
    let mut rng = stream(seed, 41);
    // 何枚かの平面で削って、割れた面を作る
    let cuts: Vec<(Vec3, f32)> = (0..11)
        .map(|_| {
            let c = rng.circle();
            let y = rng.range(-0.9, 0.9);
            let s = (1.0 - y * y).sqrt();
            (Vec3::new(c[0] * s, y, c[1] * s), rng.range(0.62, 0.92))
        })
        .collect();
    let mut m = Mesh::default();
    let mut ids = std::collections::HashMap::new();
    let faces = [
        (Vec3::X, Vec3::Y),
        (Vec3::Y, Vec3::Z),
        (Vec3::Z, Vec3::X),
        (Vec3::NEG_X, Vec3::Z),
        (Vec3::NEG_Y, Vec3::X),
        (Vec3::NEG_Z, Vec3::Y),
    ];
    for (n, u) in faces {
        let v = n.cross(u);
        let mut at = |i: u32, j: u32| {
            let f = |k: u32| k as f32 / N as f32 * 2.0 - 1.0;
            let c = n + u * f(i) + v * f(j);
            // 立方体の辺を共有する頂点をまとめる
            let key = (c * N as f32).round().as_ivec3();
            *ids.entry(key).or_insert_with(|| {
                let d = c.normalize();
                let mut r = 1.0f32;
                for (n, k) in &cuts {
                    let along = d.dot(*n);
                    if along > 0.05 {
                        r = r.min(k / along);
                    }
                }
                r *= 1.0 + 0.10 * fbm(seed, d.x * 2.0 + d.y * 1.3, d.z * 2.0 - d.y * 1.7, 4, 0.55, 0);
                r += 0.02 * perlin(seed ^ 5, d.x * 11.0 + d.y * 7.0, d.z * 11.0 - d.y * 5.0, 0);
                m.positions.push((d * r * 0.55 * Vec3::from(size)).to_array());
                m.uvs.push([d.x * 0.5 + 0.5, d.z * 0.5 + 0.5]);
                m.positions.len() as u32 - 1
            })
        };
        for j in 0..N {
            for i in 0..N {
                let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                m.indices.extend([a, b, c, a, c, d]);
            }
        }
    }
    m.compute_normals();
    let (mut bare, mut white) = (Vec::new(), Vec::new());
    for t in m.indices.as_chunks::<3>().0 {
        let up = t.iter().map(|i| m.normals[*i as usize][1]).sum::<f32>() / 3.0;
        let at = Vec3::from(m.positions[t[0] as usize]) / Vec3::from(size);
        let edge = 0.95 - 0.75 * snow + 0.18 * perlin(seed ^ 9, at.x * 6.0, at.z * 6.0, 0);
        if snow > 0.0 && up > edge { white.extend(t) } else { bare.extend(t) }
    }
    let gray = 0.13 + 0.05 * rng.unit();
    let stone = Material { name: "岩".into(), base_color: [gray * 1.04, gray, gray * 0.94, 1.0], roughness: 0.9, ..Default::default() };
    let with = |indices: Vec<u32>| {
        let mut map = std::collections::HashMap::new();
        let mut o = Mesh::default();
        for i in indices {
            let k = *map.entry(i).or_insert_with(|| {
                o.positions.push(m.positions[i as usize]);
                o.normals.push(m.normals[i as usize]);
                o.uvs.push(m.uvs[i as usize]);
                o.positions.len() as u32 - 1
            });
            o.indices.push(k);
        }
        o
    };
    let mut out = Vec::new();
    if !bare.is_empty() {
        out.push(part("岩", with(bare), stone, Textures::default()));
    }
    if !white.is_empty() {
        out.push(part("岩の雪", with(white), snow_material(), Textures::default()));
    }
    out
}
