//! 散布。R. Bridson, "Fast Poisson Disk Sampling in Arbitrary Dimensions" (2007) で間隔を保って置き、地面の条件で間引く。

use crate::noise::{fbm, smoothstep};
use crate::terrain::{Ground, stream};
use crate::{GeomError, Transform};
use glam::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// 1 つの散布で置ける数
pub const MAX: usize = 20_000;
/// 1 点の周りで試す回数 (論文の k)
const TRIES: usize = 30;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    #[serde(default)]
    pub seed: u32,
    #[serde(default)]
    pub center: [f32; 2],
    /// [x, z] の広さ (m)
    pub size: [f32; 2],
    /// 隣との最短の間隔 (m)
    pub spacing_m: f32,
    #[serde(default = "limit")]
    pub max_count: usize,
    #[serde(default = "slopes")]
    pub slope_deg: [f32; 2],
    #[serde(default = "heights")]
    pub height_m: [f32; 2],
    /// 舗装の端からの距離
    #[serde(default = "distances")]
    pub road_distance_m: [f32; 2],
    /// 0 で一様、1 で群れになる
    #[serde(default)]
    pub clump: f32,
    #[serde(default = "scales")]
    pub scale: [f32; 2],
    /// 0 で真上、1 で斜面に垂直
    #[serde(default)]
    pub align: f32,
    /// 地面に埋める深さ (m)。拡大率が掛かる
    #[serde(default)]
    pub sink_m: f32,
    /// 指定すると、面ではなく道路に沿って並べる
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along_road: Option<Along>,
}

/// 道路に沿った等間隔の並び。間隔は `spacing_m`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Along {
    /// 道路の番号 (0 から)
    #[serde(default)]
    pub road: usize,
    /// 舗装の端から外側へ (m)
    pub offset_m: f32,
    pub side: Side,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
    Both,
}

fn limit() -> usize {
    5000
}
fn slopes() -> [f32; 2] {
    [0.0, 35.0]
}
fn heights() -> [f32; 2] {
    [-10_000.0, 10_000.0]
}
fn distances() -> [f32; 2] {
    [3.0, 100_000.0]
}
fn scales() -> [f32; 2] {
    [0.8, 1.2]
}

impl Rules {
    pub fn check(&self) -> Result<(), GeomError> {
        let range = |r: &[f32; 2]| r[0].is_finite() && r[1].is_finite() && r[0] <= r[1];
        let ok = self.center.iter().all(|v| v.is_finite() && v.abs() <= 20_000.0)
            && self.size.iter().all(|v| (0.1..=20_000.0).contains(v))
            && (0.05..=1000.0).contains(&self.spacing_m)
            && (1..=MAX).contains(&self.max_count)
            && [self.slope_deg, self.height_m, self.road_distance_m, self.scale].iter().all(range)
            && self.scale[0] >= 0.01
            && self.scale[1] <= 100.0
            && [self.clump, self.align].iter().all(|v| (0.0..=1.0).contains(v))
            && self.sink_m.abs() <= 100.0
            && self.along_road.as_ref().is_none_or(|a| a.offset_m.is_finite() && a.offset_m.abs() <= 100.0);
        if !ok {
            return Err(GeomError::new("invalid_argument", "散布の値が範囲外です。間隔は 0.05 m 以上、数は 20000 までです"));
        }
        // 細かすぎる指定で、間引く前の点が膨らむのを防ぐ
        if self.along_road.is_none() && self.size[0] / self.spacing_m * (self.size[1] / self.spacing_m) > 2.0e6 {
            return Err(GeomError::new("limit_exceeded", "範囲に対して間隔が細かすぎます。範囲を狭めるか、間隔を広げてください"));
        }
        Ok(())
    }

    /// 置く場所。同じ指定と同じ地面なら、いつも同じ並びになる (INV-014)。
    pub fn place(&self, ground: &Ground) -> Result<Vec<Transform>, GeomError> {
        self.check()?;
        let mut rng = stream(self.seed, 7);
        let mut out = Vec::new();
        let mut put = |p: Vec2, yaw: Option<Quat>, out: &mut Vec<Transform>| {
            let (turn, k) = (rng.circle(), rng.unit());
            let g = ground.probe(p.x, p.y);
            let scale = self.scale[0] + (self.scale[1] - self.scale[0]) * k;
            // 半角の (cos, sin) がそのまま、鉛直軸まわりの四元数になる
            let turn = yaw.unwrap_or(Quat::from_xyzw(0.0, turn[1], 0.0, turn[0]));
            let up = Vec3::Y.lerp(g.normal.into(), self.align).normalize_or(Vec3::Y);
            out.push(Transform {
                translation: [p.x, g.height_m - self.sink_m * scale, p.y],
                rotation: (Quat::from_rotation_arc(Vec3::Y, up) * turn).normalize().to_array(),
                scale: [scale; 3],
            });
        };
        if let Some(a) = &self.along_road {
            let path = ground.paths.get(a.road).ok_or_else(|| GeomError::new("not_found", format!("道路 {} がありません", a.road)))?;
            let count = (path.length() / self.spacing_m) as usize;
            let signs: &[f32] = match a.side {
                Side::Left => &[-1.0],
                Side::Right => &[1.0],
                Side::Both => &[-1.0, 1.0],
            };
            for i in 0..=count {
                let (c, d) = path.at(i as f32 * self.spacing_m);
                for s in signs {
                    let p = Vec2::new(c.x, c.z) + Vec2::new(-d.y, d.x) * *s * (path.road.width_m * 0.5 + a.offset_m);
                    if out.len() < self.max_count && self.inside(p) {
                        // モデルの +Z を、進む向きにそろえる
                        put(p, Some(Quat::from_rotation_arc(Vec3::Z, Vec3::new(d.x, 0.0, d.y))), &mut out);
                    }
                }
            }
            return Ok(out);
        }
        let mut order: Vec<(f32, Vec2)> = Vec::new();
        let mut pick = stream(self.seed, 11);
        for p in poisson(self.size.into(), self.spacing_m, self.seed) {
            let chance = pick.unit();
            let p = p - Vec2::from(self.size) * 0.5 + Vec2::from(self.center);
            // 道路が無ければ、道路からの距離では間引かない
            let near = ground.road_distance(p.x, p.y);
            if !ground.paths.is_empty() && !(self.road_distance_m[0]..=self.road_distance_m[1]).contains(&near) {
                continue;
            }
            let g = ground.probe(p.x, p.y);
            if !(self.slope_deg[0]..=self.slope_deg[1]).contains(&g.slope_deg)
                || !(self.height_m[0]..=self.height_m[1]).contains(&g.height_m)
            {
                continue;
            }
            let scale = self.spacing_m * 9.0;
            let group = smoothstep(-0.35, 0.35, fbm(self.seed ^ 0x6b, p.x / scale, p.y / scale, 3, 0.5, 0));
            if chance < 1.0 - self.clump * (1.0 - group * group) {
                order.push((pick.unit(), p));
            }
        }
        // 上限で切るときも片側に偏らないよう、順番を混ぜてから取る
        if order.len() > self.max_count {
            order.sort_by(|a, b| a.0.total_cmp(&b.0));
            order.truncate(self.max_count);
        }
        for (_, p) in order {
            put(p, None, &mut out);
        }
        Ok(out)
    }

    fn inside(&self, p: Vec2) -> bool {
        let d = (p - Vec2::from(self.center)).abs();
        d.x <= self.size[0] * 0.5 && d.y <= self.size[1] * 0.5
    }
}

/// `size` の中に、互いに `r` 以上離れた点を敷き詰める。点の数に比例した時間で終わる。
pub fn poisson(size: Vec2, r: f32, seed: u32) -> Vec<Vec2> {
    let mut rng = stream(seed, 3);
    // 1 つの升に入る点は、多くても 1 つ
    let cell = r / 2f32.sqrt();
    let (w, h) = ((size.x / cell) as usize + 1, (size.y / cell) as usize + 1);
    let mut grid = vec![u32::MAX; w * h];
    let mut out = vec![Vec2::new(rng.unit(), rng.unit()) * size];
    let at = |p: Vec2| ((p.x / cell) as usize, (p.y / cell) as usize);
    let (i, j) = at(out[0]);
    grid[j * w + i] = 0;
    let mut active = vec![0u32];
    while !active.is_empty() {
        let k = ((rng.unit() * active.len() as f32) as usize).min(active.len() - 1);
        let from = out[active[k] as usize];
        let mut found = false;
        for _ in 0..TRIES {
            // 半径 r〜2r の輪の中から一様に選ぶ
            let d = loop {
                let d = Vec2::new(rng.range(-2.0, 2.0), rng.range(-2.0, 2.0));
                if (1.0..=4.0).contains(&d.length_squared()) {
                    break d * r;
                }
            };
            let p = from + d;
            if p.x < 0.0 || p.y < 0.0 || p.x >= size.x || p.y >= size.y {
                continue;
            }
            let (i, j) = at(p);
            let free = (j.saturating_sub(2)..(j + 3).min(h)).all(|y| {
                (i.saturating_sub(2)..(i + 3).min(w)).all(|x| {
                    let q = grid[y * w + x];
                    q == u32::MAX || out[q as usize].distance_squared(p) >= r * r
                })
            });
            if free {
                grid[j * w + i] = out.len() as u32;
                active.push(out.len() as u32);
                out.push(p);
                found = true;
                break;
            }
        }
        if !found {
            active.swap_remove(k);
        }
    }
    out
}
