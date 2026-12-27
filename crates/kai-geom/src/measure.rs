use crate::{Material, Mesh, Model};
use glam::{DVec3, Mat4, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Bounds {
    pub fn size(&self) -> [f32; 3] {
        std::array::from_fn(|i| self.max[i] - self.min[i])
    }
    pub fn center(&self) -> Vec3 {
        (Vec3::from(self.min) + Vec3::from(self.max)) * 0.5
    }
    pub fn radius(&self) -> f32 {
        Vec3::from(self.size()).length() * 0.5
    }
    pub fn union(a: Option<Bounds>, b: Bounds) -> Bounds {
        match a {
            None => b,
            Some(a) => {
                Bounds { min: std::array::from_fn(|i| a.min[i].min(b.min[i])), max: std::array::from_fn(|i| a.max[i].max(b.max[i])) }
            }
        }
    }
    pub fn corners(&self) -> [Vec3; 8] {
        std::array::from_fn(|i| {
            Vec3::new(
                if i & 1 == 0 { self.min[0] } else { self.max[0] },
                if i & 2 == 0 { self.min[1] } else { self.max[1] },
                if i & 4 == 0 { self.min[2] } else { self.max[2] },
            )
        })
    }
}

/// 変換後の頂点から求めた正確な外形。回転しても膨らまない。
pub fn bounds_of(mesh: &Mesh, m: Mat4) -> Option<Bounds> {
    let mut out: Option<(Vec3, Vec3)> = None;
    for p in &mesh.positions {
        let p = m.transform_point3(Vec3::from(*p));
        if p.is_finite() {
            out = Some(out.map_or((p, p), |(a, b)| (a.min(p), b.max(p))));
        }
    }
    out.map(|(a, b)| Bounds { min: a.to_array(), max: b.to_array() })
}

pub fn model_bounds(model: &Model, m: Mat4) -> Option<Bounds> {
    model.parts.iter().filter_map(|p| bounds_of(&p.mesh, m)).fold(None, |a, b| Some(Bounds::union(a, b)))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Measurement {
    pub parts: usize,
    pub vertices: usize,
    pub triangles: usize,
    pub bounds: Option<Bounds>,
    /// 外形寸法 [x, y, z] (m)
    pub size: [f32; 3],
    /// 表面積 (m²)
    pub area: f64,
    /// 閉じた形のときだけ意味を持つ体積 (m³)。開いた形では None
    pub volume: Option<f64>,
    pub non_finite_vertices: usize,
    pub invalid_indices: usize,
    pub degenerate_triangles: usize,
    /// 隣の面と正しくつながっていない辺の数 (同じ位置の頂点はまとめて数える)。面の向きの食い違いも含む
    pub open_edges: usize,
    pub materials: Vec<Material>,
}

pub fn measure(model: &Model) -> Measurement {
    let mut out = Measurement {
        parts: model.parts.len(),
        vertices: 0,
        triangles: 0,
        bounds: model_bounds(model, Mat4::IDENTITY),
        size: [0.0; 3],
        area: 0.0,
        volume: None,
        non_finite_vertices: 0,
        invalid_indices: 0,
        degenerate_triangles: 0,
        open_edges: 0,
        materials: Vec::new(),
    };
    out.size = out.bounds.map(|b| b.size()).unwrap_or_default();
    let mut volume = 0.0f64;
    // 材質ごとに部品が分かれていても、同じ位置の頂点はつながっているとみなす
    let mut welded = std::collections::HashMap::new();
    let mut edges: Vec<(u32, u32, i8)> = Vec::new();
    for part in &model.parts {
        let m = &part.mesh;
        out.vertices += m.positions.len();
        out.triangles += m.triangle_count();
        out.non_finite_vertices += m.positions.iter().filter(|p| !p.iter().all(|v| v.is_finite())).count();
        out.invalid_indices += m.indices.iter().filter(|i| **i as usize >= m.positions.len()).count() + m.indices.len() % 3;
        if !out.materials.contains(&part.material) {
            out.materials.push(part.material.clone());
        }
        let ids = weld(m, &mut welded);
        edges.reserve(m.indices.len());
        for t in m.indices.as_chunks::<3>().0 {
            let idx = [t[0] as usize, t[1] as usize, t[2] as usize];
            if idx.iter().any(|i| *i >= m.positions.len()) {
                continue;
            }
            let [a, b, c] = idx.map(|i| Vec3::from(m.positions[i]).as_dvec3());
            if !(a.is_finite() && b.is_finite() && c.is_finite()) {
                continue;
            }
            let cross = (b - a).cross(c - a);
            let longest = (b - a).length_squared().max((c - a).length_squared()).max((c - b).length_squared());
            // 最長辺に対して高さがほぼ 0 の三角形
            if longest == 0.0 || cross.length() / longest < 1.0e-7 {
                out.degenerate_triangles += 1;
                continue;
            }
            out.area += cross.length() * 0.5;
            volume += DVec3::dot(a, b.cross(c)) / 6.0;
            let w = idx.map(|i| ids[i]);
            for (p, q) in [(w[0], w[1]), (w[1], w[2]), (w[2], w[0])] {
                edges.push(if p < q { (p, q, 1) } else { (q, p, -1) });
            }
        }
    }
    // 閉じた立体では、どの辺も両隣の面から逆向きに 1 度ずつ通られる。枚数の偶奇だけでは、重なった開いた面を閉じていると誤る
    edges.sort_unstable();
    out.open_edges = edges.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)).filter(|g| g.iter().map(|e| i64::from(e.2)).sum::<i64>() != 0).count();
    if out.triangles > 0 && out.open_edges == 0 && out.invalid_indices == 0 && out.non_finite_vertices == 0 {
        out.volume = Some(volume);
    }
    out
}

/// 材質の組が同じか。順番と、8 ビットの色を経由したときの丸め (線形で 0.005 まで) は違いとみなさない。
pub fn same_materials(a: &[Material], b: &[Material]) -> bool {
    let near = |x: &[f32], y: &[f32]| x.iter().zip(y).all(|(p, q)| (p - q).abs() <= 0.005);
    let same = |x: &Material, y: &Material| {
        x.name == y.name
            && x.double_sided == y.double_sided
            && near(&x.base_color, &y.base_color)
            && near(&x.emissive, &y.emissive)
            && near(&[x.metallic, x.roughness], &[y.metallic, y.roughness])
    };
    a.iter().all(|x| b.iter().any(|y| same(x, y))) && b.iter().all(|y| a.iter().any(|x| same(x, y)))
}

/// 物体 `object` を、`placed` で置く前に戻したときの外形寸法。
/// 頼んだ回転と移動のとおりに置かれていれば、置く前の寸法と一致する。向きの違いは、重心や全体の体積では分からない。
pub fn size_before_placing(model: &Model, object: &str, placed: Mat4) -> Option<[f32; 3]> {
    let back = placed.inverse();
    let parts = model.parts.iter().filter(|p| p.object_name() == object);
    parts.filter_map(|p| bounds_of(&p.mesh, back)).reduce(|a, b| Bounds::union(Some(a), b)).map(|b| b.size())
}

/// 同じ座標の頂点に同じ番号を振る (UV や法線で割れた頂点を位相としてつなぐ)。
fn weld(m: &Mesh, map: &mut std::collections::HashMap<[u32; 3], u32>) -> Vec<u32> {
    map.reserve(m.positions.len());
    m.positions
        .iter()
        .map(|p| {
            // +0.0 を足して -0.0 と 0.0 を同じにする
            let key = p.map(|v| (v + 0.0).to_bits());
            let next = map.len() as u32;
            *map.entry(key).or_insert(next)
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Pass,
    Fail,
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub id: String,
    pub title: String,
    pub status: CheckStatus,
    pub detail: String,
}

impl Check {
    pub fn new(id: &str, title: &str, ok: bool, detail: String) -> Self {
        let status = if ok { CheckStatus::Pass } else { CheckStatus::Fail };
        Self { id: id.into(), title: title.into(), status, detail }
    }
    pub fn unverified(id: &str, title: &str, why: &str) -> Self {
        Self { id: id.into(), title: title.into(), status: CheckStatus::Unverified, detail: why.into() }
    }
    /// 寸法の一致。許容誤差は最大寸法の 1e-4 倍か 0.01 mm の大きい方。
    pub fn size(id: &str, title: &str, expected: [f32; 3], actual: [f32; 3]) -> Self {
        let tol = (expected.iter().fold(0.0f32, |a, b| a.max(b.abs())) * 1.0e-4).max(1.0e-5);
        let diff = (0..3).map(|i| (expected[i] - actual[i]).abs()).fold(0.0f32, f32::max);
        Self::new(id, title, diff <= tol, format!("期待 {expected:?} m / 実測 {actual:?} m / 差 {diff:.6} / 許容 {tol:.6}"))
    }
}

/// 形状の健全性。
pub fn validate(m: &Measurement) -> Vec<Check> {
    vec![
        Check::new("geometry.present", "形状がある", m.triangles > 0, format!("三角形 {}", m.triangles)),
        Check::new("geometry.finite", "座標がすべて有限値", m.non_finite_vertices == 0, format!("異常な頂点 {}", m.non_finite_vertices)),
        Check::new("geometry.indices", "インデックスが範囲内", m.invalid_indices == 0, format!("異常な番号 {}", m.invalid_indices)),
        Check::new("geometry.degenerate", "縮退面がない", m.degenerate_triangles == 0, format!("縮退面 {}", m.degenerate_triangles)),
    ]
}

/// 確かめていないものがあれば合格にしない (INV-008)。
pub fn overall(checks: &[Check]) -> CheckStatus {
    if checks.iter().any(|c| c.status == CheckStatus::Fail) {
        CheckStatus::Fail
    } else if checks.is_empty() || checks.iter().any(|c| c.status == CheckStatus::Unverified) {
        CheckStatus::Unverified
    } else {
        CheckStatus::Pass
    }
}
