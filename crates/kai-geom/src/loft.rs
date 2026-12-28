//! 断面 (点の輪) を並べ、間を滑らかにつないだ閉じた立体 (ADR 0011、契約 §5.1)。

use crate::{GeomError, Mesh};
use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};

/// 1 つの部品の三角形の上限。
pub const MAX_TRIANGLES: usize = 200_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}

/// 点の列に沿う折れ目。`first`〜`last` の断面だけに効く。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Crease {
    pub point: usize,
    pub strength: f32,
    #[serde(default)]
    pub first: Option<usize>,
    #[serde(default)]
    pub last: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SectionCrease {
    pub section: usize,
    pub strength: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repeat {
    pub axis: Axis,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Loft {
    /// 断面の並び。点の数はすべて同じ。面はすべての点を通る
    pub sections: Vec<Vec<[f32; 3]>>,
    #[serde(default)]
    pub mirror: Option<Axis>,
    /// 最後の断面を最初につなぐ
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub creases: Vec<Crease>,
    #[serde(default)]
    pub section_creases: Vec<SectionCrease>,
    /// [断面の間, 点の間] の分割
    #[serde(default = "steps")]
    pub steps: [u32; 2],
    #[serde(default)]
    pub repeat: Option<Repeat>,
}

fn steps() -> [u32; 2] {
    [4, 4]
}

fn bad(m: impl Into<String>) -> GeomError {
    GeomError::new("invalid_argument", m)
}

fn too_many() -> GeomError {
    GeomError::new("limit_exceeded", format!("曲面の三角形は、1 つの部品で {MAX_TRIANGLES} 枚までです。steps を減らしてください"))
}

/// 折り返した後の輪と、折れ目の強さ (断面ごと・点ごと)。
struct Rings {
    points: Vec<Vec<DVec3>>,
    crease: Vec<Vec<f64>>,
    along: Vec<f64>,
    /// すべての点が同じ位置にある端の断面
    apex: Vec<bool>,
}

impl Loft {
    /// 作る前に分かる三角形の数の上限。
    pub fn triangle_limit(&self) -> usize {
        let flat = |s: &&Vec<[f32; 3]>| s.iter().all(|p| *p == s[0]);
        let mut around = self.sections.first().map_or(0, Vec::len);
        if let Some(axis) = self.mirror {
            // 折り返す面の上の点は二重にならない
            let on = self
                .sections
                .iter()
                .find(|s| !flat(s))
                .map_or(0, |s| [s.first(), s.last()].iter().flatten().filter(|p| p[axis as usize] == 0.0).count());
            around = around.saturating_mul(2).saturating_sub(on);
        }
        let [a, b] = self.steps.map(|v| v as usize);
        let spans = if self.closed { self.sections.len() } else { self.sections.len().saturating_sub(1) };
        let n = around.saturating_mul(b);
        // 帯は 1 周で 2n 枚、端のふたは n 枚まで。1 点に閉じる端は、ふたが無く、隣の帯も半分になる
        let ends =
            if self.closed { 0 } else { [self.sections.first(), self.sections.last()].iter().flatten().filter(|s| !flat(s)).count() };
        let bands = spans.saturating_mul(a).saturating_mul(2);
        let one = (if self.closed { bands } else { bands.saturating_add(ends).saturating_sub(2 - ends) }).saturating_mul(n);
        one.saturating_mul(self.repeat.as_ref().map_or(1, |r| r.count as usize))
    }

    fn rings(&self) -> Result<Rings, GeomError> {
        let (m, n) = (self.sections.len(), self.sections.first().map_or(0, Vec::len));
        if !(2..=128).contains(&m) || (self.closed && m < 3) {
            return Err(bad("断面は 2〜128 個 (closed では 3 個以上) で指定してください"));
        }
        // 折り返しは両端の点を見るので、その前に確かめる
        if n < 2 {
            return Err(bad("断面の点は 2 個以上 (折り返した後で 3 個以上) で指定してください"));
        }
        if let Some(i) = self.sections.iter().position(|s| s.len() != n) {
            return Err(bad(format!("断面 {i} の点の数が、断面 0 ({n} 点) と違います")));
        }
        if self.sections.iter().flatten().flatten().any(|v| !v.is_finite() || v.abs() > 1.0e4) {
            return Err(bad("断面の点は、±10000 m の範囲の数で指定してください"));
        }
        if !self.steps.iter().all(|s| (1..=16).contains(s)) {
            return Err(bad("steps は 1〜16 で指定してください"));
        }
        if self.repeat.as_ref().is_some_and(|r| !(2..=64).contains(&r.count)) {
            return Err(bad("repeat の count は 2〜64 で指定してください"));
        }
        let unit = |v: f32| (0.0..=1.0).contains(&v);
        let mut along = vec![0.0; m];
        for c in &self.section_creases {
            if c.section >= m || !unit(c.strength) {
                return Err(bad("section_creases の断面の番号か強さ (0〜1) が範囲外です"));
            }
            along[c.section] = f64::from(c.strength);
        }
        let mut half = vec![vec![0.0; n]; m];
        for c in &self.creases {
            let (a, b) = (c.first.unwrap_or(0), c.last.unwrap_or(m - 1));
            if c.point >= n || a > b || b >= m || !unit(c.strength) {
                return Err(bad("creases の点・断面の番号か強さ (0〜1) が範囲外です"));
            }
            half[a..=b].iter_mut().for_each(|s| s[c.point] = f64::from(c.strength));
        }
        let apex: Vec<bool> = self.sections.iter().map(|s| s.iter().all(|p| *p == s[0])).collect();
        if let Some(i) = (0..m).find(|i| apex[*i] && (self.closed || (*i != 0 && *i != m - 1))) {
            return Err(bad(format!("断面 {i} がつぶれています。1 点に閉じられるのは、両端の断面だけです")));
        }
        let mut points: Vec<Vec<DVec3>> = self.sections.iter().map(|s| s.iter().map(|p| DVec3::from(p.map(f64::from))).collect()).collect();
        if let Some(axis) = self.mirror {
            self.mirror_rings(axis as usize, &apex, &mut points, &mut half)?;
        }
        if !(3..=128).contains(&points[0].len()) {
            return Err(bad("断面の点は、折り返した後で 3〜128 個になるようにしてください"));
        }
        for (i, ring) in points.iter().enumerate().filter(|(i, _)| !apex[*i]) {
            if let Some(j) = (0..ring.len()).find(|j| ring[*j].distance(ring[(j + 1) % ring.len()]) < 1.0e-6) {
                return Err(bad(format!("断面 {i} の点 {j} と次の点が、ほとんど同じ位置にあります")));
            }
        }
        Ok(Rings { points, crease: half, along, apex })
    }

    fn mirror_rings(&self, k: usize, apex: &[bool], points: &mut [Vec<DVec3>], crease: &mut [Vec<f64>]) -> Result<(), GeomError> {
        let n = points[0].len();
        let solid = || points.iter().zip(apex).filter(|(_, a)| !**a).map(|(p, _)| p);
        let side = solid().flatten().map(|p| p[k]).find(|v| *v != 0.0).map_or(1.0, f64::signum);
        if solid().flatten().any(|p| p[k] * side < 0.0) {
            return Err(bad("mirror では、断面の点を片側だけに書いてください"));
        }
        if solid().any(|s| s[1..n.max(2) - 1].iter().any(|p| p[k] == 0.0)) {
            return Err(bad("mirror で折り返す面の上に置けるのは、断面の最初と最後の点だけです"));
        }
        if points.iter().zip(apex).any(|(s, a)| *a && s[0][k] != 0.0) {
            return Err(bad("mirror では、1 点に閉じる端を、折り返す面の上に置いてください"));
        }
        let mut on = [false; 2];
        for (i, at) in [(0, 0), (1, n - 1)] {
            on[i] = solid().any(|s| s[at][k] == 0.0);
            if on[i] && solid().any(|s| s[at][k] != 0.0) {
                return Err(bad("折り返す面の上に置く点は、すべての断面でそろえてください"));
            }
        }
        for (p, c) in points.iter_mut().zip(crease) {
            for j in (usize::from(on[0])..n - usize::from(on[1])).rev() {
                let mut q = p[j];
                q[k] = -q[k];
                p.push(q);
                c.push(c[j]);
            }
        }
        Ok(())
    }

    /// 面を作り、閉じていて、折り返しも自己交差も無いことを確かめる。
    pub fn build(&self) -> Result<Mesh, GeomError> {
        // ふたの張り方で数枚だけ減ることがあるので、その分は通して、できた数で確かめる
        if self.triangle_limit() > MAX_TRIANGLES + 4 * 64 {
            return Err(too_many());
        }
        let r = self.rings()?;
        let [along, around] = self.steps.map(|v| v as usize);
        let rows: Vec<Vec<DVec3>> = r
            .points
            .iter()
            .zip(&r.crease)
            .zip(&r.apex)
            .map(|((p, c), apex)| if *apex { vec![p[0]; p.len() * around] } else { curve(p, c, around, true) })
            .collect();
        let n = rows[0].len();
        if let Some(axis) = self.mirror {
            let k = axis as usize;
            let half = (self.sections[0].len() - 1) * around;
            let side = rows.iter().flat_map(|s| &s[..=half]).map(|p| p[k]).fold(0.0, |a: f64, b| if b.abs() > a.abs() { b } else { a });
            if rows.iter().flat_map(|s| &s[..=half]).any(|p| p[k] * side.signum() < -1.0e-6) {
                return Err(bad("つないだ面が、折り返す面を越えています。面の近くの点を離してください"));
            }
        }
        let columns: Vec<Vec<DVec3>> =
            (0..n).map(|i| curve(&rows.iter().map(|s| s[i]).collect::<Vec<_>>(), &r.along, along, self.closed)).collect();
        let count = columns[0].len();
        let mut pos: Vec<[f32; 3]> = Vec::with_capacity(count * n + 2);
        // 各輪の先頭の番号と、1 点に閉じているか
        let mut start = Vec::with_capacity(count);
        for i in 0..count {
            let point = !self.closed && ((i == 0 && r.apex[0]) || (i == count - 1 && r.apex[r.apex.len() - 1]));
            start.push((pos.len() as u32, point));
            pos.extend(columns.iter().take(if point { 1 } else { n }).map(|c| c[i].as_vec3().to_array()));
        }
        let mut tri: Vec<[u32; 3]> = Vec::new();
        let at = |pos: &[[f32; 3]], i: u32| DVec3::from(pos[i as usize].map(f64::from));
        for i in 0..if self.closed { count } else { count - 1 } {
            let ((a, pa), (b, pb)) = (start[i], start[(i + 1) % count]);
            for j in 0..n as u32 {
                let k = (j + 1) % n as u32;
                match (pa, pb) {
                    (true, true) => return Err(bad("断面がすべて 1 点につぶれています")),
                    (true, false) => tri.push([a, b + j, b + k]),
                    (false, true) => tri.push([a + j, b, a + k]),
                    _ => {
                        let [p, q, s, t] = [a + j, b + j, b + k, a + k];
                        // 短い方の対角線で割る
                        if at(&pos, p).distance_squared(at(&pos, s)) <= at(&pos, q).distance_squared(at(&pos, t)) {
                            tri.extend([[p, q, s], [p, s, t]]);
                        } else {
                            tri.extend([[p, q, t], [q, s, t]]);
                        }
                    }
                }
            }
        }
        if !self.closed {
            for (i, reverse) in [(0, false), (count - 1, true)] {
                let (a, point) = start[i];
                if !point {
                    let ring: Vec<u32> = (a..a + n as u32).collect();
                    let cap = fill(&mut pos, &ring);
                    tri.extend(cap.into_iter().map(|[x, y, z]| if reverse { [x, z, y] } else { [x, y, z] }));
                }
            }
        }
        if tri.len() * self.repeat.as_ref().map_or(1, |r| r.count as usize) > MAX_TRIANGLES {
            return Err(too_many());
        }
        // 点の回る順によらず、外向きにそろえる
        let volume: f64 = tri.iter().map(|t| t.map(|i| at(&pos, i))).map(|[a, b, c]| a.dot(b.cross(c))).sum();
        if volume < 0.0 {
            tri.iter_mut().for_each(|t| t.swap(1, 2));
        }
        inspect(&pos, &tri)?;
        if let Some(r) = &self.repeat {
            let axis = [DVec3::X, DVec3::Y, DVec3::Z][r.axis as usize];
            let (one, size) = (pos.clone(), pos.len() as u32);
            let faces = tri.clone();
            for i in 1..r.count {
                let q = DQuat::from_axis_angle(axis, f64::from(i) / f64::from(r.count) * std::f64::consts::TAU);
                pos.extend(one.iter().map(|p| (q * DVec3::from(p.map(f64::from))).as_vec3().to_array()));
                tri.extend(faces.iter().map(|t| t.map(|v| v + size * i)));
            }
        }
        let mut mesh = Mesh { positions: pos, indices: tri.into_iter().flatten().collect(), ..Default::default() };
        mesh.compute_normals();
        Ok(mesh)
    }
}

/// 点を必ず通る 3 次曲線。`steps` 等分した点を返す。折れ目では、両側の傾きを別々に決める。
fn curve(p: &[DVec3], crease: &[f64], steps: usize, periodic: bool) -> Vec<DVec3> {
    let n = p.len();
    let spans = if periodic { n } else { n - 1 };
    let d: Vec<f64> = (0..spans).map(|i| p[i].distance(p[(i + 1) % n]).max(1.0e-12)).collect();
    let s: Vec<DVec3> = (0..spans).map(|i| (p[(i + 1) % n] - p[i]) / d[i]).collect();
    // 弦の長さで重みを付けた傾き。開いた端では None
    let smooth = |i: usize| -> Option<DVec3> {
        if !periodic && (i == 0 || i == n - 1) {
            return None;
        }
        let (a, b) = ((i + n - 1) % n, i);
        Some((s[a] * d[b] + s[b] * d[a]) / (d[a] + d[b]))
    };
    let mut out = Vec::with_capacity(spans * steps + 1);
    for i in 0..spans {
        let j = (i + 1) % n;
        let (m0, m1) = (smooth(i), smooth(j));
        let (c0, c1) = (if m0.is_some() { crease[i] } else { 1.0 }, if m1.is_some() { crease[j] } else { 1.0 });
        let (m0, m1) = (m0.unwrap_or(s[i]), m1.unwrap_or(s[i]));
        // 折れた側では曲がりを 0 にする。両側が折れていれば直線になる
        let free = |other: DVec3, c: f64| ((s[i] * 3.0 - other) / 2.0).lerp(s[i], c);
        let (t0, t1) = (m0.lerp(free(m1, c1), c0) * d[i], m1.lerp(free(m0, c0), c1) * d[i]);
        for k in 0..steps {
            let t = k as f64 / steps as f64;
            let (t2, t3) = (t * t, t * t * t);
            out.push(p[i] * (2.0 * t3 - 3.0 * t2 + 1.0) + t0 * (t3 - 2.0 * t2 + t) + p[j] * (3.0 * t2 - 2.0 * t3) + t1 * (t3 - t2));
        }
    }
    if !periodic {
        out.push(p[n - 1]);
    }
    out
}

/// 端の輪を三角形でふさぐ。中心から張れない形 (曲がった帯など) は、耳を切り取っていく。
fn fill(pos: &mut Vec<[f32; 3]>, ring: &[u32]) -> Vec<[u32; 3]> {
    let p: Vec<DVec3> = ring.iter().map(|i| DVec3::from(pos[*i as usize].map(f64::from))).collect();
    let n = p.len();
    let center = p.iter().sum::<DVec3>() / n as f64;
    let normal = (0..n).map(|i| (p[i] - center).cross(p[(i + 1) % n] - center)).sum::<DVec3>().normalize_or_zero();
    // 面の向きから見た、三角形の良さ。裏返りは負、つぶれは 0
    let shape = |a: DVec3, b: DVec3, c: DVec3| {
        let longest = a.distance_squared(b).max(b.distance_squared(c)).max(c.distance_squared(a));
        (b - a).cross(c - a).dot(normal) / longest.max(1.0e-30)
    };
    if (0..n).all(|i| shape(center, p[i], p[(i + 1) % n]) > 1.0e-3) {
        let c = pos.len() as u32;
        pos.push(center.as_vec3().to_array());
        return (0..n).map(|i| [c, ring[i], ring[(i + 1) % n]]).collect();
    }
    let ear = |left: &[usize], i: usize| -> f64 {
        let m = left.len();
        let [a, b, c] = [left[(i + m - 1) % m], left[i], left[(i + 1) % m]];
        let q = shape(p[a], p[b], p[c]);
        let inside = |x: usize| {
            x != a
                && x != b
                && x != c
                && [(a, b), (b, c), (c, a)].iter().all(|(u, v)| (p[*v] - p[*u]).cross(p[x] - p[*u]).dot(normal) >= 0.0)
        };
        if q <= 0.0 || left.iter().any(|x| inside(*x)) { f64::MIN } else { q }
    };
    let mut left: Vec<usize> = (0..n).collect();
    let mut score: Vec<f64> = (0..n).map(|i| ear(&left, i)).collect();
    let mut out = Vec::with_capacity(n);
    while left.len() > 3 {
        let m = left.len();
        let i = (0..m).max_by(|a, b| score[*a].total_cmp(&score[*b])).unwrap_or(0);
        out.push([left[(i + m - 1) % m], left[i], left[(i + 1) % m]]);
        left.remove(i);
        score.remove(i);
        let m = m - 1;
        for j in [(i + m - 1) % m, i % m] {
            score[j] = ear(&left, j);
        }
    }
    out.push([left[0], left[1], left[2]]);
    out.into_iter().map(|t| t.map(|i| ring[i])).collect()
}

/// 縮退・開いた縁・折り返し・自己交差。
fn inspect(pos: &[[f32; 3]], tri: &[[u32; 3]]) -> Result<(), GeomError> {
    let p: Vec<DVec3> = pos.iter().map(|v| DVec3::from(v.map(f64::from))).collect();
    let near = |t: &[u32; 3]| {
        let c = t.iter().map(|i| p[*i as usize]).sum::<DVec3>() / 3.0;
        format!("[{:.3}, {:.3}, {:.3}] の付近", c.x, c.y, c.z)
    };
    let mut normals = Vec::with_capacity(tri.len());
    let mut edges = std::collections::HashMap::with_capacity(tri.len() * 3);
    for (i, t) in tri.iter().enumerate() {
        let [a, b, c] = t.map(|i| p[i as usize]);
        let cross = (b - a).cross(c - a);
        let longest = a.distance_squared(b).max(b.distance_squared(c)).max(c.distance_squared(a));
        // 界の計測の「縮退面」より少し厳しく見る
        if longest == 0.0 || cross.length() / longest < 1.0e-6 {
            return Err(bad(format!("曲面の一部がつぶれています ({})。点の間隔を離してください", near(t))));
        }
        normals.push(cross.normalize());
        for (x, y) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if edges.insert((x, y), i).is_some() {
                return Err(bad(format!("曲面の縁が重なっています ({})", near(t))));
            }
        }
    }
    for ((x, y), i) in &edges {
        match edges.get(&(*y, *x)) {
            None => return Err(bad(format!("曲面に開いた縁があります ({})", near(&tri[*i])))),
            Some(j) if normals[*i].dot(normals[*j]) < -0.9999 => {
                return Err(bad(format!("曲面が折り返しています ({})。点の並びを確認してください", near(&tri[*i]))));
            }
            _ => {}
        }
    }
    match crossing(&p, tri) {
        Some((a, b)) => Err(bad(format!(
            "曲面が自分自身と交わっています ({}と、{})。断面の間隔か点の並びを直してください",
            near(&tri[a]),
            near(&tri[b])
        ))),
        None => Ok(()),
    }
}

type Aabb = (DVec3, DVec3);

fn overlap(a: &Aabb, b: &Aabb) -> bool {
    a.0.cmple(b.1).all() && b.0.cmple(a.1).all()
}

/// 交わっている三角形の組を 1 つ探す。
fn crossing(p: &[DVec3], tri: &[[u32; 3]]) -> Option<(usize, usize)> {
    let of = |i: usize| tri[i].map(|v| p[v as usize]);
    let boxes: Vec<Aabb> = (0..tri.len()).map(of).map(|[a, b, c]| (a.min(b).min(c), a.max(b).max(c))).collect();
    let mut order: Vec<usize> = (0..tri.len()).collect();
    // 二分木。葉は order の範囲を持ち、枝は (左, 右) を持つ
    struct Node {
        bounds: Aabb,
        range: (usize, usize),
        next: Option<(usize, usize)>,
    }
    fn grow(nodes: &mut Vec<Node>, order: &mut [usize], base: usize, boxes: &[Aabb]) -> usize {
        let bounds = order.iter().map(|i| boxes[*i]).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))).unwrap_or_default();
        let id = nodes.len();
        nodes.push(Node { bounds, range: (base, base + order.len()), next: None });
        if order.len() > 4 {
            let size = bounds.1 - bounds.0;
            let k = if size.x >= size.y && size.x >= size.z {
                0
            } else if size.y >= size.z {
                1
            } else {
                2
            };
            let mid = order.len() / 2;
            order.select_nth_unstable_by(mid, |a, b| (boxes[*a].0[k] + boxes[*a].1[k]).total_cmp(&(boxes[*b].0[k] + boxes[*b].1[k])));
            let (l, r) = order.split_at_mut(mid);
            let left = grow(nodes, l, base, boxes);
            let right = grow(nodes, r, base + mid, boxes);
            nodes[id].next = Some((left, right));
        }
        id
    }
    let mut nodes = Vec::new();
    grow(&mut nodes, &mut order, 0, &boxes);
    let mut stack = Vec::new();
    for i in 0..tri.len() {
        stack.push(0);
        while let Some(k) = stack.pop() {
            let node = &nodes[k];
            if !overlap(&node.bounds, &boxes[i]) {
                continue;
            }
            if let Some((l, r)) = node.next {
                stack.extend([l, r]);
                continue;
            }
            for &j in &order[node.range.0..node.range.1] {
                if j > i
                    && overlap(&boxes[i], &boxes[j])
                    && (pierce(p, &tri[i], &tri[j]) || pierce(p, &tri[j], &tri[i]) || flat_overlap(of(i), of(j)))
                {
                    return Some((i, j));
                }
            }
        }
    }
    None
}

/// 三角形 `a` の辺が、三角形 `b` を突き抜けているか。`b` と点を共有する辺は見ない。
fn pierce(p: &[DVec3], a: &[u32; 3], b: &[u32; 3]) -> bool {
    let [x, y, z] = b.map(|i| p[i as usize]);
    let side = |u: DVec3, v: DVec3, w: DVec3, q: DVec3| (v - u).cross(w - u).dot(q - u);
    [(a[0], a[1]), (a[1], a[2]), (a[2], a[0])].iter().any(|(s, e)| {
        if b.contains(s) || b.contains(e) {
            return false;
        }
        let (s, e) = (p[*s as usize], p[*e as usize]);
        if side(x, y, z, s) * side(x, y, z, e) >= 0.0 {
            return false;
        }
        let v = [side(s, e, x, y), side(s, e, y, z), side(s, e, z, x)];
        v.iter().all(|v| *v >= 0.0) || v.iter().all(|v| *v <= 0.0)
    })
}

/// 同じ平面にある 2 つの三角形が、面積を持って重なっているか。辺や点で触れるだけなら重なりとしない。
fn flat_overlap(a: [DVec3; 3], b: [DVec3; 3]) -> bool {
    let cross = |t: [DVec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]);
    // 大きい方の面で測る。小さい面の向きは、f32 の丸めで傾きやすい
    let (a, b) = if cross(a).length_squared() < cross(b).length_squared() { (b, a) } else { (a, b) };
    let normal = cross(a).normalize_or_zero();
    // 点の位置は f32 に丸めてある
    let error = a.iter().chain(&b).map(|p| p.abs().max_element()).fold(0.0, f64::max) * 4.0e-7;
    if b.iter().any(|p| (*p - a[0]).dot(normal).abs() > error) {
        return false;
    }
    // 間を分ける直線が、どの辺の向きにも無ければ重なっている
    [a, b].iter().all(|t| {
        (0..3).all(|i| {
            let axis = (t[(i + 1) % 3] - t[i]).cross(normal).normalize_or_zero();
            let span = |t: &[DVec3; 3]| t.iter().map(|p| p.dot(axis)).fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
            let ((l0, h0), (l1, h1)) = (span(&a), span(&b));
            h0.min(h1) - l0.max(l1) > error * 4.0
        })
    })
}
