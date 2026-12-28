//! 気流を解くための格子。形を格子に写し、面の向きと、滑らせてよい面かを決める (ADR 0015、契約 §12)。
//! 中では、前を +X、上を +Y に置き直して扱う。

use crate::{GeomError, Model};
use glam::Vec3;
use serde::{Deserialize, Serialize};

pub const MAX_CELLS: usize = 12_000_000;
/// 面のすぐ外の空気。下の桁は `Domain::near` の番号
pub const NEAR: u32 = 0x8000_0000;
/// 車輪の番号はここから始まる。1 は止まった面、0 は空気
pub const WHEEL: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Front {
    #[serde(rename = "+x")]
    PlusX,
    #[serde(rename = "-x")]
    MinusX,
    #[serde(rename = "+z")]
    PlusZ,
    #[serde(rename = "-z")]
    MinusZ,
}

impl Front {
    /// 前が +X になるように回す。
    fn turn(self, p: Vec3) -> Vec3 {
        match self {
            Self::PlusX => p,
            Self::MinusX => Vec3::new(-p.x, p.y, -p.z),
            Self::PlusZ => Vec3::new(p.z, p.y, -p.x),
            Self::MinusZ => Vec3::new(-p.z, p.y, p.x),
        }
    }
}

/// 転がる車輪。名前がどれかで始まる部品を 1 組にする。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wheel {
    pub parts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Domain {
    pub n: [usize; 3],
    /// 格子 1 つの大きさ (m)
    pub dx: f32,
    /// 格子の端の位置 (m)。床の高さは 0
    pub origin: [f32; 3],
    pub length: f32,
    pub cells: Vec<u32>,
    /// 面のすぐ外の格子の番号と、面の向き (xyz)・滑らせる強さ (w)
    pub near: Vec<u32>,
    pub normals: Vec<[f32; 4]>,
    /// 左右の半分だけか
    pub half: bool,
    /// 回転の中心 (x, y)・幅の位置・半径 (m)
    pub wheels: Vec<[f32; 4]>,
    pub frontal_area: f32,
    pub blockage: f32,
    /// 床との隙間 (格子の数)。床が無いか、触れていれば None
    pub gap: Option<f32>,
    /// 面の出入りの数が合わず、隣で補った列の割合
    pub repaired: f32,
    /// 絵にする断面 (z の番号)
    pub slices: Vec<usize>,
    /// 出口の手前で粘りを上げる幅 (格子の数)
    pub sponge: usize,
    /// 空気の勢いを測る面 (x の番号)。形の後ろと前にあり、形には掛からない
    pub planes: [usize; 2],
}

impl Domain {
    pub fn id(&self, x: usize, y: usize, z: usize) -> usize {
        (z * self.n[1] + y) * self.n[0] + x
    }
    pub fn at(&self, x: usize, y: usize, z: usize) -> Vec3 {
        Vec3::from(self.origin) + (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * self.dx
    }
}

pub fn is_solid(cell: u32) -> bool {
    cell != 0 && cell < NEAR
}

fn bad(m: impl Into<String>) -> GeomError {
    GeomError::new("invalid_argument", m)
}

/// 面を横切る所: 高さ (格子)、入るなら +1・出るなら -1、部品の組。
type Hit = (f32, i32, u8);

/// 組ごとに出入りの数が合っているか。
fn balanced(h: &[Hit], groups: usize) -> bool {
    let mut sum = [0i32; 16];
    h.iter().for_each(|h| sum[h.2 as usize] += h.1);
    sum[..groups].iter().all(|s| *s == 0)
}

pub fn domain(model: &Model, front: Front, ground: bool, resolution: u32, wheels: &[Wheel]) -> Result<Domain, GeomError> {
    if !(16..=240).contains(&resolution) {
        return Err(bad("cells は 16〜240 で指定してください"));
    }
    if wheels.len() > 8 || wheels.iter().any(|w| w.parts.is_empty() || w.parts.iter().any(|p| p.trim().is_empty())) {
        return Err(bad("車輪は 8 組まで、それぞれ部品の名前の始まりを 1 つ以上指定してください"));
    }
    // 部品の組: 0 は車体、1 からは車輪
    let mut parts: Vec<(u8, Vec<Vec3>, &[u32])> = Vec::new();
    for p in &model.parts {
        let mine: Vec<usize> =
            (0..wheels.len()).filter(|k| wheels[*k].parts.iter().any(|n| p.object_name().starts_with(n.as_str()))).collect();
        if mine.len() > 1 {
            return Err(bad(format!("「{}」が 2 つ以上の車輪に当てはまります", p.object_name())));
        }
        let points: Vec<Vec3> = p.mesh.positions.iter().map(|v| front.turn(Vec3::from(*v))).collect();
        if points.iter().any(|p| !p.is_finite()) || p.mesh.indices.iter().any(|i| *i as usize >= points.len()) {
            return Err(bad("形に異常な頂点があるため、気流を計算できません"));
        }
        parts.push((mine.first().map_or(0, |k| *k as u8 + 1), points, &p.mesh.indices));
    }
    let bounds = |group: Option<u8>| {
        let points = parts.iter().filter(|p| group.is_none_or(|g| p.0 == g)).flat_map(|p| &p.1);
        points.fold(None, |b: Option<(Vec3, Vec3)>, p| Some(b.map_or((*p, *p), |(lo, hi)| (lo.min(*p), hi.max(*p)))))
    };
    let (lo, hi) = bounds(None).ok_or_else(|| bad("形がありません"))?;
    let size = hi - lo;
    if size.min_element() < size.max_element() * 1.0e-3 {
        return Err(bad("平らな形のまわりの気流は計算できません"));
    }
    // 前後・左右の中央を 0 に、床 (宙に浮かせるときは形の中央) を高さ 0 にする
    let shift = Vec3::new((lo.x + hi.x) * 0.5, if ground { lo.y } else { (lo.y + hi.y) * 0.5 }, (lo.z + hi.z) * 0.5);
    let dx = size.x / resolution as f32;
    let reach = size.x.max(size.y * 3.5).max(size.z * 2.2);
    let count = |v: f32| (v / dx).ceil().max(1.0) as usize;
    let (behind, ahead) = (count(size.x * 0.5 + reach * 0.95), count(size.x * 0.5 + reach * 0.45));
    // 前後の短い形でも、周りが狭くて空気が速まることのない広さを取る
    let around = reach * 0.63;
    let below = if ground { 0 } else { count(around.max(size.y * 1.75)) };
    let above = count(around.max(size.y * if ground { 2.5 } else { 1.75 }));
    let side = count(around.max(size.z * 1.5));
    let full = [behind + ahead, below + above, side * 2];
    let too_many = |cells: Option<usize>| {
        cells
            .filter(|c| *c <= MAX_CELLS)
            .ok_or_else(|| GeomError::new("limit_exceeded", format!("格子が {MAX_CELLS} 個を超えます。cells を小さくしてください")))
    };
    // 左右対称なら半分で済む。どちらになるかは写してみないと分からないので、ここでは倍まで認める
    let total = full[0].checked_mul(full[1]).and_then(|v| v.checked_mul(full[2])).filter(|v| *v <= MAX_CELLS * 2);
    let total = total.ok_or_else(|| too_many(None).unwrap_err())?;
    let origin = Vec3::new(-(behind as f32), -(below as f32), -(side as f32)) * dx;

    let mut rims = Vec::new();
    for (k, wheel) in wheels.iter().enumerate() {
        let (a, b) =
            bounds(Some(k as u8 + 1)).ok_or_else(|| bad(format!("車輪「{}」に当てはまる部品がありません", wheel.parts.join("・"))))?;
        let (w, h) = (b.x - a.x, b.y - a.y);
        if (w - h).abs() > w.max(h) * 0.05 {
            return Err(bad(format!(
                "車輪「{}」が、横から見て円になっていません。前後の車輪は別の組にしてください",
                wheel.parts.join("・")
            )));
        }
        let c = (a + b) * 0.5 - shift;
        rims.push([c.x, c.y, 0.0, w.max(h) * 0.5]);
    }

    let columns = cross(&parts, full, dx, origin + shift);
    let (mut grid, repaired) = fill(columns, full, wheels.len() + 1, total);
    drop(parts);
    let row = full[0] * full[1];
    let (mut solid, mut differ) = (0usize, 0usize);
    let (mut rolling, mut uneven) = (0usize, 0usize);
    // 同じ軸と半径なら、左右を別の組にしていても同じ動き
    let same_roll = |a: u32, b: u32| {
        let (p, q) = (rims[(a - WHEEL) as usize], rims[(b - WHEEL) as usize]);
        a == b || p.iter().zip(q).all(|(p, q)| (p - q).abs() < dx * 0.05)
    };
    for z in 0..side {
        let (a, b) = (&grid[z * row..(z + 1) * row], &grid[(full[2] - 1 - z) * row..(full[2] - z) * row]);
        solid += a.iter().chain(b).filter(|c| **c != 0).count();
        differ += a.iter().zip(b).filter(|(a, b)| (**a != 0) != (**b != 0)).count() * 2;
        // 形が同じでも、片側だけが回るなら流れは左右で違う
        for (a, b) in a.iter().zip(b).filter(|(a, b)| **a != 0 && **b != 0 && (**a).max(**b) >= WHEEL) {
            rolling += 1;
            uneven += usize::from((*a).min(*b) < WHEEL || !same_roll(*a, *b));
        }
    }
    if solid == 0 {
        return Err(bad("形が格子より細かく、写せませんでした。cells を大きくしてください"));
    }
    let half = differ as f32 <= solid as f32 * 0.005 && uneven as f32 <= rolling as f32 * 0.02;
    let (n, origin) = if half {
        grid.drain(..side * row);
        ([full[0], full[1], side], Vec3::new(origin.x, origin.y, 0.0))
    } else {
        (full, origin)
    };
    too_many(Some(n[0] * n[1] * n[2]))?;

    let mut d = Domain {
        n,
        dx,
        origin: origin.to_array(),
        length: size.x,
        cells: grid,
        near: vec![],
        normals: vec![],
        half,
        wheels: rims,
        frontal_area: 0.0,
        blockage: 0.0,
        gap: None,
        repaired,
        slices: vec![],
        sponge: 0,
        planes: [0; 2],
    };
    close_pockets(&mut d);
    (d.sponge, d.planes) = measuring_planes(&d)?;
    let front_cells = (0..n[2])
        .map(|z| (0..n[1]).filter(|y| d.cells[d.id(0, *y, z)..d.id(0, *y, z) + n[0]].iter().any(|c| *c != 0)).count())
        .sum::<usize>();
    d.frontal_area = front_cells as f32 * dx * dx * if half { 2.0 } else { 1.0 };
    d.blockage = front_cells as f32 / (n[1] * n[2]) as f32;
    if ground {
        d.gap = clearance(&d);
    }
    d.slices = vec![if half { 1.min(n[2] - 1) } else { n[2] / 2 }];
    if !d.wheels.is_empty() {
        let wheel = (0..n[2]).max_by_key(|z| d.cells[z * n[0] * n[1]..(z + 1) * n[0] * n[1]].iter().filter(|c| **c >= WHEEL).count());
        d.slices.extend(wheel);
    }
    surface(&mut d);
    Ok(d)
}

/// 縦の線と面の交点を集める。
fn cross(parts: &[(u8, Vec<Vec3>, &[u32])], n: [usize; 3], dx: f32, origin: Vec3) -> Vec<Vec<Hit>> {
    let mut hits: Vec<Vec<Hit>> = vec![vec![]; n[0] * n[2]];
    for (group, points, indices) in parts {
        for t in indices.as_chunks::<3>().0 {
            let v = t.map(|i| ((points[i as usize] - origin) / dx - 0.5).as_dvec3());
            let area = (v[1].x - v[0].x) * (v[2].z - v[0].z) - (v[2].x - v[0].x) * (v[1].z - v[0].z);
            if area == 0.0 {
                continue;
            }
            let (a, b) = (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]));
            let range = |lo: f64, hi: f64, n: usize| (lo.ceil().max(0.0) as usize)..((hi.floor() + 1.0).clamp(0.0, n as f64) as usize);
            for z in range(a.z - 1.0, b.z + 1.0, n[2]) {
                for x in range(a.x - 1.0, b.x, n[0]) {
                    // 面の辺の真上を避けるため、わずかにずらす。左右は鏡写しにずらし、対称な形を対称に写す
                    let (px, pz) = (x as f64 + 1.37e-4, z as f64 + if z * 2 < n[2] { -2.11e-4 } else { 2.11e-4 });
                    let w = |p: glam::DVec3, q: glam::DVec3| ((q.x - p.x) * (pz - p.z) - (px - p.x) * (q.z - p.z)) / area;
                    let w = [w(v[1], v[2]), w(v[2], v[0]), w(v[0], v[1])];
                    if w.iter().all(|w| *w >= 0.0) {
                        let y = w[0] * v[0].y + w[1] * v[1].y + w[2] * v[2].y;
                        // 下を向いた面で中に入り、上を向いた面で外へ出る
                        hits[z * n[0] + x].push((y as f32, if area > 0.0 { 1 } else { -1 }, *group));
                    }
                }
            }
        }
    }
    hits
}

/// 出入りの数から中身を埋める。重なった部品も 1 つの塊になる。
fn fill(mut hits: Vec<Vec<Hit>>, n: [usize; 3], groups: usize, total: usize) -> (Vec<u32>, f32) {
    // 辺の真上を通った列は、出入りの数が合わないことがある。そのまま埋めると天井まで壁が立つので、隣の合っている列で補う
    let odd: Vec<usize> = (0..hits.len()).filter(|i| !balanced(&hits[*i], groups)).collect();
    for &i in &odd {
        let (x, z) = ((i % n[0]) as i64, (i / n[0]) as i64);
        let near = [(1, 0), (-1, 0), (0, 1), (0, -1), (2, 0), (-2, 0), (0, 2), (0, -2)];
        let good = near.iter().map(|(a, b)| (x + a, z + b)).filter(|(x, z)| *x >= 0 && *z >= 0 && *x < n[0] as i64 && *z < n[2] as i64);
        let good = good.map(|(x, z)| z as usize * n[0] + x as usize).find(|j| balanced(&hits[*j], groups));
        hits[i] = good.map_or(vec![], |j| hits[j].clone());
    }
    let used = hits.iter().filter(|h| !h.is_empty()).count().max(1);
    let mut grid = vec![0u32; total];
    for (i, h) in hits.iter_mut().enumerate().filter(|(_, h)| !h.is_empty()) {
        let (x, z) = (i % n[0], i / n[0]);
        h.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut k, mut depth) = (0, [0i32; 16]);
        for y in 0..n[1] {
            while k < h.len() && h[k].0 <= y as f32 {
                depth[h[k].2 as usize] += h[k].1;
                k += 1;
            }
            // 車体と車輪が重なる所は車体とみなす
            let c = depth.iter().position(|d| *d != 0).map_or(0, |g| if g == 0 { 1 } else { WHEEL + g as u32 - 1 });
            grid[(z * n[1] + y) * n[0] + x] = c;
        }
    }
    (grid, odd.len() as f32 / used as f32)
}

/// 外とつながっていない隙間は、流れに関わらないので埋める。
fn close_pockets(d: &mut Domain) {
    let n = d.n;
    let mut open = vec![false; d.cells.len()];
    let mut stack = vec![d.cells.len() - 1];
    while let Some(c) = stack.pop() {
        if open[c] || d.cells[c] != 0 {
            continue;
        }
        open[c] = true;
        let (x, y, z) = (c % n[0], c / n[0] % n[1], c / (n[0] * n[1]));
        for (k, i, m) in [(1, x, n[0]), (n[0], y, n[1]), (n[0] * n[1], z, n[2])] {
            if i > 0 {
                stack.push(c - k);
            }
            if i + 1 < m {
                stack.push(c + k);
            }
        }
    }
    for (c, open) in d.cells.iter_mut().zip(open) {
        if !open && *c == 0 {
            *c = 1;
        }
    }
}

/// 空気の勢いを測る面を、形から離して置く。面が形に掛かると、形の一部しか測れない。
fn measuring_planes(d: &Domain) -> Result<(usize, [usize; 2]), GeomError> {
    let n = d.n[0];
    let filled = |x: &usize| d.cells.iter().skip(*x).step_by(n).any(|c| *c != 0);
    let (Some(rear), Some(fore)) = ((0..n).find(filled), (0..n).rev().find(filled)) else {
        return Err(bad("形がありません"));
    };
    // 面のすぐ外 (3 格子) では流れが乱れているので、4 格子は空ける
    let sponge = (rear / 3).clamp(1, 40);
    let planes = [(sponge + 12).min(rear.saturating_sub(4)), (n - 12.min(n)).max(fore + 4)];
    if planes[0] <= sponge || planes[1] + 2 >= n {
        return Err(bad("形の前後に、力を測る場所を取れません。cells を大きくしてください"));
    }
    Ok((sponge, planes))
}

/// 床との隙間の、狭い方から 1 割の所の広さ (格子の数)。
fn clearance(d: &Domain) -> Option<f32> {
    let n = d.n;
    let mut gaps: Vec<usize> = Vec::new();
    for z in 0..n[2] {
        for x in 0..n[0] {
            match (0..n[1]).find(|y| d.cells[d.id(x, *y, z)] != 0) {
                Some(y) if y > 0 && d.cells[d.id(x, y, z)] == 1 => gaps.push(y),
                _ => {}
            }
        }
    }
    gaps.sort_unstable();
    gaps.get(gaps.len() / 10).map(|g| *g as f32)
}

const AROUND: i32 = 3;

/// 面のすぐ外の格子と、周りの固体の偏りから求めた面の向き。
fn surface(d: &mut Domain) {
    let n = d.n;
    let near_offsets: Vec<[i32; 3]> = ball(1, 2);
    let wide: Vec<[i32; 3]> = ball(AROUND, 10);
    // 半分だけ解くときは、対称面の向こうを写しで補う。床の向こうは補わない (狭い床下で上の面と打ち消し合う)
    let look = |x: i32, y: i32, z: i32| -> Option<usize> {
        let z = if z < 0 && d.half { -1 - z } else { z };
        let inside = x >= 0 && y >= 0 && z >= 0 && x < n[0] as i32 && y < n[1] as i32 && z < n[2] as i32;
        inside.then(|| (z as usize * n[1] + y as usize) * n[0] + x as usize)
    };
    let place = |c: usize| ((c % n[0]) as i32, (c / n[0] % n[1]) as i32, (c / (n[0] * n[1])) as i32);
    let around = |c: usize, o: &[[i32; 3]]| -> Vec<(Vec3, usize)> {
        let (x, y, z) = place(c);
        o.iter().filter_map(|v| look(x + v[0], y + v[1], z + v[2]).map(|i| (Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32), i))).collect()
    };
    let near: Vec<u32> = (0..d.cells.len())
        .filter(|c| d.cells[*c] == 0 && (1..n[0] - 1).contains(&(c % n[0])))
        .filter(|c| around(*c, &near_offsets).iter().any(|(_, i)| d.cells[*i] != 0))
        .map(|c| c as u32)
        .collect();
    let mut index = std::collections::HashMap::with_capacity(near.len());
    let normals: Vec<Vec3> = near
        .iter()
        .enumerate()
        .map(|(k, c)| {
            index.insert(*c as usize, k);
            let away = around(*c as usize, &wide).into_iter().filter(|(_, i)| d.cells[*i] != 0).map(|(v, _)| -v / v.length_squared());
            away.sum::<Vec3>().normalize_or_zero()
        })
        .collect();
    // 3 格子の間に向きが大きく変わる所 (角) では滑らせない。空気は角で剥がれる
    let slip = |k: usize, c: u32| {
        let turned = around(c as usize, &wide).into_iter().filter_map(|(_, i)| index.get(&i)).map(|j| normals[k].dot(normals[*j]));
        let most = turned.fold(1.0f32, f32::min).clamp(-1.0, 1.0).acos().to_degrees();
        1.0 - ((most - 30.0) / 25.0).clamp(0.0, 1.0)
    };
    let packed = near.iter().enumerate().map(|(k, c)| normals[k].extend(slip(k, *c)).to_array()).collect();
    for (k, c) in near.iter().enumerate() {
        d.cells[*c as usize] = NEAR + k as u32;
    }
    (d.near, d.normals) = (near, packed);
}

fn ball(r: i32, max: i32) -> Vec<[i32; 3]> {
    let side = -r..=r;
    let all = side.clone().flat_map(|z| side.clone().flat_map(move |y| (-r..=r).map(move |x| [x, y, z])));
    all.filter(|v| (1..=max).contains(&v.iter().map(|a| a * a).sum::<i32>())).collect()
}
