//! 地形と道路。高さは式で決まり、格子は中心ほど細かい (ADR 0014)。

use crate::noise::{Rng, fbm, hash, perlin, ridged, smoothstep, unit};
use crate::texture::{Image, Texture, Textures, fill_rows, srgb8};
use crate::{GeomError, Material, Mesh, Model, Part};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// 計算の版。式を変えるときは増やし、古い番号の計算も残す (INV-014)。
pub const GENERATOR: u32 = 1;
const TEXTURE: u32 = 2048;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Relief {
    Flat,
    /// 一定の斜面。`direction_deg` の向きへ登る (0 が +Z、90 が +X)
    Slope {
        grade_percent: f32,
        direction_deg: f32,
    },
    /// 道路 (無ければ Z 軸) に沿った谷と、その両側の山
    Mountains {
        height_m: f32,
        /// 山 1 つの広さ
        feature_m: f32,
        /// 道から山の裾まで
        valley_m: f32,
        /// 谷の中のなだらかな起伏
        rolling_m: f32,
    },
    /// 登録した高さマップ。黒が `low_m`、白が `high_m`
    HeightMap {
        resource: String,
        low_m: f32,
        high_m: f32,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Terrain {
    #[serde(default = "generator")]
    pub generator: u32,
    #[serde(default)]
    pub seed: u32,
    /// 1 辺 (m)。中心は原点
    pub size_m: f32,
    /// 1 辺の区切りの数
    #[serde(default = "cells")]
    pub cells: u32,
    /// 中心の細かさ。1 で等間隔、小さいほど中心に集める
    #[serde(default = "focus")]
    pub focus: f32,
    pub relief: Relief,
    #[serde(default)]
    pub surface: Surface,
}

/// 地表の見た目。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Surface {
    /// 0 で雪なし、1 で急な崖のほかは一面の雪
    pub snow: f32,
    /// これより高いと雪が増える (m)
    pub snow_line_m: f32,
    /// 岩が出始める傾き
    pub rock_slope_deg: f32,
    pub soil: [f32; 3],
    pub rock: [f32; 3],
    pub snow_color: [f32; 3],
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            snow: 0.0,
            snow_line_m: 0.0,
            rock_slope_deg: 38.0,
            soil: [0.10, 0.12, 0.05],
            rock: [0.17, 0.155, 0.14],
            snow_color: [0.86, 0.88, 0.91],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Road {
    /// 中心線が通る点 [x, z]
    pub points: Vec<[f32; 2]>,
    #[serde(default = "width")]
    pub width_m: f32,
    /// 舗装の端から、元の地形に戻るまで
    #[serde(default = "shoulder")]
    pub shoulder_m: f32,
    /// 路肩と中央に残る雪 (0〜1)
    #[serde(default)]
    pub snow: f32,
    #[serde(default = "yes")]
    pub markings: bool,
}

fn generator() -> u32 {
    GENERATOR
}
fn cells() -> u32 {
    512
}
fn focus() -> f32 {
    0.15
}
fn width() -> f32 {
    7.0
}
fn shoulder() -> f32 {
    12.0
}
fn yes() -> bool {
    true
}

fn bad<T>(m: &str) -> Result<T, GeomError> {
    Err(GeomError::new("invalid_argument", m))
}

// 偶数の格子は左上 a と右下 d を結ぶ。描画と接触の高さで同じ側を使う。
fn diagonal_ad(i: u32, j: u32) -> bool {
    (i + j).is_multiple_of(2)
}

impl Terrain {
    /// 平地・一定斜面の描画用格子を、実際の対角線と同じ分け方で補間する。
    /// 外側の三角形への外挿や、道路との交差解決はしない。
    pub fn marked_height(&self, x: f32, z: f32, marks: &[&crate::impact::Impact]) -> Option<f32> {
        let half = self.size_m / 2.;
        if self.cells < 2 || x.abs() > half || z.abs() > half {
            return None;
        }
        let slope = match self.relief {
            Relief::Flat => Vec2::ZERO,
            Relief::Slope { grade_percent, direction_deg } => {
                let a = direction_deg.to_radians();
                Vec2::new(a.sin(), a.cos()) * grade_percent * 0.01
            }
            _ => return None,
        };
        let axis = |v: f32| {
            let coord = |i: u32| warp(self.focus, i as f32 / self.cells as f32 * 2. - 1.) * half;
            let (mut lo, mut hi) = (0, self.cells);
            while hi - lo > 1 {
                let mid = lo + (hi - lo) / 2;
                if coord(mid) <= v {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let (a, b) = (coord(lo), coord(hi));
            (lo, a, b, (v - a) / (b - a))
        };
        let (i, x0, x1, u) = axis(x);
        let (j, z0, z1, v) = axis(z);
        let height = |x, z| {
            let p = Vec3::new(x, slope.dot(Vec2::new(x, z)), z);
            p.y + crate::impact::displacement(p, marks).0
        };
        let (a, b, c, d) = (height(x0, z0), height(x1, z0), height(x0, z1), height(x1, z1));
        Some(if !diagonal_ad(i, j) {
            if u + v <= 1. { a + (b - a) * u + (c - a) * v } else { d + (c - d) * (1. - u) + (b - d) * (1. - v) }
        } else if u >= v {
            a + (b - a) * u + (d - b) * v
        } else {
            a + (c - a) * v + (d - c) * u
        })
    }

    pub fn check(&self) -> Result<(), GeomError> {
        if self.generator != GENERATOR && !(self.generator == 2 && matches!(self.relief, Relief::Flat | Relief::Slope { .. })) {
            return Err(GeomError::new("unsupported", format!("地形の計算の版 {} には未対応です", self.generator)));
        }
        if !(10.0..=20_000.0).contains(&self.size_m)
            || !(16..=1024).contains(&self.cells)
            || !self.cells.is_multiple_of(2)
            || !(0.05..=1.0).contains(&self.focus)
        {
            return bad("地形は 1 辺 10〜20000 m、区切りは 16〜1024 の偶数、focus は 0.05〜1 で指定してください");
        }
        let ok = match self.relief {
            Relief::Flat => true,
            Relief::Slope { grade_percent, direction_deg } => grade_percent.abs() <= 200.0 && direction_deg.abs() <= 360.0,
            Relief::Mountains { height_m, feature_m, valley_m, rolling_m } => {
                (0.0..=6000.0).contains(&height_m)
                    && (10.0..=20_000.0).contains(&feature_m)
                    && (0.0..=10_000.0).contains(&valley_m)
                    && (0.0..=200.0).contains(&rolling_m)
            }
            Relief::HeightMap { low_m, high_m, .. } => low_m.abs() <= 10_000.0 && high_m.abs() <= 10_000.0 && low_m < high_m,
        };
        if !ok {
            return bad("地形の起伏の値が範囲外です");
        }
        let s = &self.surface;
        let unit = |v: &f32| (0.0..=1.0).contains(v);
        if !unit(&s.snow)
            || !s.snow_line_m.is_finite()
            || !(0.0..=90.0).contains(&s.rock_slope_deg)
            || !s.soil.iter().chain(&s.rock).chain(&s.snow_color).all(unit)
        {
            return bad("地表の値が範囲外です");
        }
        Ok(())
    }
}

impl Road {
    pub fn check(&self) -> Result<(), GeomError> {
        if !(2..=200).contains(&self.points.len()) || !self.points.iter().flatten().all(|v| v.is_finite() && v.abs() <= 10_000.0) {
            return bad("道路の点は 2〜200 個、±10000 m 以内で指定してください");
        }
        if self.points.windows(2).any(|w| Vec2::from(w[0]).distance(w[1].into()) < 1.0) {
            return bad("道路の隣り合う点は 1 m 以上離してください");
        }
        if !(1.0..=60.0).contains(&self.width_m) || !(0.5..=200.0).contains(&self.shoulder_m) || !(0.0..=1.0).contains(&self.snow) {
            return bad("道路の幅は 1〜60 m、路肩は 0.5〜200 m、雪は 0〜1 で指定してください");
        }
        Ok(())
    }
}

/// 白黒の高さマップ (0〜1)。
#[derive(Debug, Clone, PartialEq)]
pub struct HeightMap {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

impl HeightMap {
    pub const MAX_SIDE: u32 = 4097;

    pub fn read(bytes: &[u8]) -> Result<Self, GeomError> {
        let e = |m: String| GeomError::new("invalid_file", format!("高さマップを読めません: {m}"));
        if image::guess_format(bytes).ok() != Some(image::ImageFormat::Png) {
            return Err(GeomError::new("unsupported", "高さマップは PNG にしてください"));
        }
        let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png)
            .into_dimensions()
            .map_err(|x| e(x.to_string()))?;
        if w < 2 || h < 2 || w > Self::MAX_SIDE || h > Self::MAX_SIDE {
            return Err(GeomError::new("limit_exceeded", format!("高さマップは 1 辺 2〜{} px にしてください ({w} × {h})", Self::MAX_SIDE)));
        }
        let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).map_err(|x| e(x.to_string()))?.into_luma16();
        Ok(Self { width: w as usize, height: h as usize, data: img.pixels().map(|p| f32::from(p.0[0]) / 65535.0).collect() })
    }

    fn sample(&self, u: f32, v: f32) -> f32 {
        let (x, y) = (u.clamp(0.0, 1.0) * (self.width - 1) as f32, v.clamp(0.0, 1.0) * (self.height - 1) as f32);
        let (i, j) = ((x as usize).min(self.width - 2), (y as usize).min(self.height - 2));
        let (a, b) = (x - i as f32, y - j as f32);
        let g = |i: usize, j: usize| self.data[j * self.width + i];
        let top = g(i, j) + (g(i + 1, j) - g(i, j)) * a;
        let low = g(i, j + 1) + (g(i + 1, j + 1) - g(i, j + 1)) * a;
        top + (low - top) * b
    }
}

/// 1 m ごとに刻んだ道路の中心線。
pub struct Path {
    pub road: Road,
    pub points: Vec<Vec3>,
    /// 始点からの道のり
    pub along: Vec<f32>,
    /// 32 m の升ごとの、近くにある区間
    buckets: std::collections::HashMap<(i32, i32), Vec<u32>>,
    coarse: Vec<Vec2>,
}

const BUCKET: f32 = 32.0;

impl Path {
    /// 一様な Catmull–Rom で点を通し、1 m ごとに並べ直す。
    fn line(road: &Road) -> Vec<Vec2> {
        let p: Vec<Vec2> = road.points.iter().map(|v| Vec2::from(*v)).collect();
        let n = p.len();
        let get = |i: isize| {
            if i < 0 {
                p[0] * 2.0 - p[1]
            } else if i as usize >= n {
                p[n - 1] * 2.0 - p[n - 2]
            } else {
                p[i as usize]
            }
        };
        let mut fine = vec![p[0]];
        for i in 0..n - 1 {
            let (a, b, c, d) = (get(i as isize - 1), p[i], p[i + 1], get(i as isize + 2));
            let steps = (b.distance(c) * 4.0).ceil().max(4.0) as usize;
            for k in 1..=steps {
                let t = k as f32 / steps as f32;
                let (t2, t3) = (t * t, t * t * t);
                fine.push((b * 2.0 + (c - a) * t + (a * 2.0 - b * 5.0 + c * 4.0 - d) * t2 + (b * 3.0 - a - c * 3.0 + d) * t3) * 0.5);
            }
        }
        let mut out = vec![p[0]];
        let mut need = 1.0;
        for w in fine.windows(2) {
            let (mut from, len) = (w[0], w[0].distance(w[1]));
            let mut left = len;
            while left >= need {
                from += (w[1] - w[0]) / len * need;
                out.push(from);
                left -= need;
                need = 1.0;
            }
            need -= left;
        }
        out
    }

    fn new(road: &Road, raw: impl Fn(f32, f32) -> f32) -> Self {
        let line = Self::line(road);
        let base: Vec<f32> = line.iter().map(|p| raw(p.x, p.y)).collect();
        // 前後 40 m でならす。2 回重ねて、角の無い勾配にする
        let mut y = base;
        for _ in 0..2 {
            let mut sum = vec![0.0f64; y.len() + 1];
            for (i, v) in y.iter().enumerate() {
                sum[i + 1] = sum[i] + f64::from(*v);
            }
            y = (0..y.len())
                .map(|i| {
                    // 端では窓を縮め、左右を同じ幅に保つ
                    let r = 40.min(i).min(y.len() - 1 - i);
                    ((sum[i + r + 1] - sum[i - r]) / (2 * r + 1) as f64) as f32
                })
                .collect();
        }
        let points: Vec<Vec3> = line.iter().zip(&y).map(|(p, y)| Vec3::new(p.x, *y, p.y)).collect();
        let mut buckets: std::collections::HashMap<(i32, i32), Vec<u32>> = Default::default();
        for (i, p) in line.iter().enumerate().take(line.len() - 1) {
            let c = ((p.x / BUCKET).floor() as i32, (p.y / BUCKET).floor() as i32);
            for dx in -1..=1 {
                for dz in -1..=1 {
                    buckets.entry((c.0 + dx, c.1 + dz)).or_default().push(i as u32);
                }
            }
        }
        let mut along = vec![0.0; points.len()];
        for i in 1..points.len() {
            along[i] = along[i - 1] + points[i].distance(points[i - 1]);
        }
        let mut coarse: Vec<Vec2> = line.iter().step_by(36).copied().collect();
        coarse.push(*line.last().expect("not empty"));
        Self { road: road.clone(), points, along, buckets, coarse }
    }

    /// 中心線までの (距離, その地点の高さ, 道のり)。31 m より遠ければ None。
    pub fn nearest(&self, x: f32, z: f32) -> Option<(f32, f32, f32)> {
        let p = Vec2::new(x, z);
        let list = self.buckets.get(&((x / BUCKET).floor() as i32, (z / BUCKET).floor() as i32))?;
        let mut best: Option<(f32, f32, f32)> = None;
        for i in list {
            let i = *i as usize;
            let (a, b) = (self.points[i], self.points[i + 1]);
            let (a2, d) = (Vec2::new(a.x, a.z), Vec2::new(b.x - a.x, b.z - a.z));
            let t = ((p - a2).dot(d) / d.length_squared().max(1.0e-9)).clamp(0.0, 1.0);
            let dist = p.distance(a2 + d * t);
            if best.is_none_or(|b| dist < b.0) {
                best = Some((dist, a.y + (b.y - a.y) * t, self.along[i] + (self.along[i + 1] - self.along[i]) * t));
            }
        }
        best.filter(|b| b.0 < BUCKET - 1.0)
    }

    /// 遠くでも使える、おおよその距離。
    fn far(&self, x: f32, z: f32) -> f32 {
        let p = Vec2::new(x, z);
        self.coarse
            .windows(2)
            .map(|w| {
                let d = w[1] - w[0];
                p.distance(w[0] + d * ((p - w[0]).dot(d) / d.length_squared().max(1.0e-9)).clamp(0.0, 1.0))
            })
            .fold(f32::MAX, f32::min)
    }

    pub fn length(&self) -> f32 {
        self.along.last().copied().unwrap_or(0.0)
    }

    /// 道のり `s` の地点と、進む向き (水平)。
    pub fn at(&self, s: f32) -> (Vec3, Vec2) {
        let i = self.along.partition_point(|v| *v <= s).clamp(1, self.points.len() - 1);
        let (a, b) = (self.points[i - 1], self.points[i]);
        let t = ((s - self.along[i - 1]) / (self.along[i] - self.along[i - 1]).max(1.0e-6)).clamp(0.0, 1.0);
        (a.lerp(b, t), Vec2::new(b.x - a.x, b.z - a.z).normalize_or(Vec2::Y))
    }

    pub fn max_grade_percent(&self) -> f32 {
        self.points
            .windows(2)
            .map(|w| (w[1].y - w[0].y).abs() / Vec2::new(w[1].x - w[0].x, w[1].z - w[0].z).length().max(1.0e-6) * 100.0)
            .fold(0.0, f32::max)
    }
}

/// 地形と道路を合わせた地面。地形が無ければ、高さ 0 の面として答える。
pub struct Ground {
    pub terrain: Option<Terrain>,
    pub paths: Vec<Path>,
    map: Option<HeightMap>,
    slope: Vec2,
}

/// 舗装の上面が、削った地形より高い分
const LIFT: f32 = 0.06;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Probe {
    pub height_m: f32,
    pub slope_deg: f32,
    pub normal: [f32; 3],
    /// 乗っている道路の番号
    pub road: Option<usize>,
}

impl Ground {
    pub fn new(terrain: Option<&Terrain>, roads: &[Road], map: Option<HeightMap>) -> Result<Self, GeomError> {
        let mut slope = Vec2::ZERO;
        if let Some(t) = terrain {
            t.check()?;
            if let Relief::Slope { grade_percent, direction_deg } = t.relief {
                let a = direction_deg.to_radians();
                slope = Vec2::new(a.sin(), a.cos()) * grade_percent * 0.01;
            }
            if matches!(t.relief, Relief::HeightMap { .. }) != map.is_some() {
                return Err(GeomError::new("not_found", "高さマップがありません"));
            }
        }
        let mut g = Self { terrain: terrain.cloned(), paths: vec![], map, slope };
        for r in roads {
            r.check()?;
            let p = Path::new(r, |x, z| g.relief(x, z, 0.0));
            g.paths.push(p);
        }
        Ok(g)
    }

    /// 道路で削る前の高さ。`from_road` は谷の中心までの距離。
    fn relief(&self, x: f32, z: f32, from_road: f32) -> f32 {
        let Some(t) = &self.terrain else { return 0.0 };
        match t.relief {
            Relief::Flat => 0.0,
            Relief::Slope { .. } => self.slope.dot(Vec2::new(x, z)),
            Relief::HeightMap { low_m, high_m, .. } => {
                let v = self.map.as_ref().map_or(0.0, |m| m.sample(x / t.size_m + 0.5, z / t.size_m + 0.5));
                low_m + (high_m - low_m) * v
            }
            Relief::Mountains { height_m, feature_m, valley_m, rolling_m } => {
                let (u, v) = (x / feature_m, z / feature_m);
                let roll = fbm(t.seed ^ 0x51, x / 90.0, z / 90.0, 4, 0.45, 0) * rolling_m;
                let mask = smoothstep(valley_m, valley_m + feature_m * 1.2, from_road);
                if mask <= 0.0 {
                    return roll;
                }
                // 座標をゆがめ、尾根がまっすぐ並ぶのを避ける
                let (wx, wz) =
                    (fbm(t.seed ^ 0xa3, u * 1.3, v * 1.3, 3, 0.5, 0) * 0.35, fbm(t.seed ^ 0xb7, u * 1.3, v * 1.3, 3, 0.5, 0) * 0.35);
                let peak = ridged(t.seed, u + wx, v + wz, 9);
                let broad = 0.55 + 0.45 * fbm(t.seed ^ 0xc9, u * 0.45, v * 0.45, 2, 0.5, 0);
                roll + mask * (0.18 + peak * 1.25) * broad * height_m
            }
        }
    }

    /// その場所での格子の間隔。
    fn spacing(&self, x: f32, z: f32) -> f32 {
        self.terrain.as_ref().map_or(1.0, |t| {
            let s = |v: f32| {
                let u = unwarp(t.focus, (v * 2.0 / t.size_m).clamp(-1.0, 1.0));
                (t.focus + 3.0 * (1.0 - t.focus) * u * u) * t.size_m / t.cells as f32
            };
            s(x).max(s(z))
        })
    }

    /// 地形の面の高さ (道路の下は削ってある)。
    pub fn terrain_height(&self, x: f32, z: f32) -> f32 {
        let far = match (&self.terrain, self.paths.is_empty()) {
            (Some(Terrain { relief: Relief::Mountains { .. }, .. }), true) => x.abs(),
            (Some(Terrain { relief: Relief::Mountains { .. }, .. }), false) => {
                self.paths.iter().map(|p| p.far(x, z)).fold(f32::MAX, f32::min)
            }
            _ => 0.0,
        };
        let mut h = self.relief(x, z, far);
        for p in &self.paths {
            let Some((d, y, _)) = p.nearest(x, z) else { continue };
            // 格子が粗い所では、間の三角形が舗装を突き抜けないように広く深く削る
            let gap = self.spacing(x, z);
            let half = p.road.width_m * 0.5 + 0.4 + gap;
            let k = smoothstep(half, (half + p.road.shoulder_m).min(BUCKET - 1.0).max(half + 0.5), d);
            h = (y - LIFT - gap * 0.03) * (1.0 - k) + h * k;
        }
        h
    }

    fn pavement(&self, x: f32, z: f32) -> Option<(usize, f32)> {
        self.paths.iter().enumerate().find_map(|(i, p)| p.nearest(x, z).filter(|n| n.0 <= p.road.width_m * 0.5).map(|n| (i, n.1)))
    }

    /// 物を置く高さ。
    pub fn height(&self, x: f32, z: f32) -> f32 {
        self.pavement(x, z).map_or_else(|| self.terrain_height(x, z), |p| p.1)
    }

    pub fn road_distance(&self, x: f32, z: f32) -> f32 {
        self.paths.iter().map(|p| p.nearest(x, z).map_or_else(|| p.far(x, z), |n| n.0) - p.road.width_m * 0.5).fold(f32::MAX, f32::min)
    }

    pub fn probe(&self, x: f32, z: f32) -> Probe {
        const E: f32 = 0.5;
        let road = self.pavement(x, z);
        let h = |x: f32, z: f32| match road {
            // 舗装の端で、路肩の段差を傾きに数えない
            Some((i, y)) => self.paths[i].nearest(x, z).map_or(y, |n| n.1),
            None => self.terrain_height(x, z),
        };
        let n = Vec3::new(h(x - E, z) - h(x + E, z), 2.0 * E, h(x, z - E) - h(x, z + E)).normalize();
        Probe {
            height_m: self.height(x, z),
            slope_deg: n.y.clamp(-1.0, 1.0).acos().to_degrees(),
            normal: n.to_array(),
            road: road.map(|r| r.0),
        }
    }

    /// 表示と交換のための形。
    pub fn build(&self) -> Option<Model> {
        let mut parts = Vec::new();
        if let Some(t) = &self.terrain {
            parts.extend(self.terrain_parts(t));
        }
        for (i, p) in self.paths.iter().enumerate() {
            parts.push(pavement(p, i));
        }
        (!parts.is_empty()).then_some(Model { parts, warnings: vec![] })
    }

    fn terrain_parts(&self, t: &Terrain) -> Vec<Part> {
        let n = t.cells as usize;
        let half = t.size_m * 0.5;
        let place = |i: f32| warp(t.focus, i * 2.0 - 1.0) * half;
        let side = n + 1;
        let mut positions = vec![[0.0f32; 3]; side * side];
        fill_rows(&mut positions, side, |j, row| {
            let z = place(j as f32 / n as f32);
            for (i, p) in row.iter_mut().enumerate() {
                let x = place(i as f32 / n as f32);
                *p = [x, self.terrain_height(x, z), z];
            }
        });
        let mut whole = Mesh { positions, ..Default::default() };
        for j in 0..n as u32 {
            for i in 0..n as u32 {
                let a = j * side as u32 + i;
                let (b, c, d) = (a + 1, a + side as u32, a + side as u32 + 1);
                // 対角線の向きを交互にして、同じ向きの筋が出るのを避ける
                whole.indices.extend(if diagonal_ad(i, j) { [a, c, d, a, d, b] } else { [a, c, b, b, c, d] });
            }
        }
        whole.compute_normals();
        let mesh_normals = whole.normals.clone();
        let (color, rough, normal) = self.surface(t, &mesh_normals, side);
        let shared =
            Textures { base_color: Some(Texture::clamped(color)), metallic_roughness: Some(Texture::clamped(rough)), ..Default::default() };
        let material = Material { name: "地表".into(), base_color: [1.0; 4], roughness: 1.0, ..Default::default() };
        let detail = Texture { uv1: true, strength: 0.35, ..Texture::new(Arc::new(grain(t.seed))) };
        let split = n / 4;
        let mut out = Vec::new();
        // 中心と外側で分け、近くは細かい粒、遠くは岩肌の法線を使う。境目の頂点は同じ値なので、すき間は出ない
        for (name, near) in [("地形 (中心)", true), ("地形 (外側)", false)] {
            let mut map = vec![u32::MAX; side * side];
            let mut m = Mesh::default();
            for (k, tri) in whole.indices.as_chunks::<3>().0.iter().enumerate() {
                let (i, j) = (k / 2 % n, k / 2 / n);
                let inside = (split..n - split).contains(&i) && (split..n - split).contains(&j);
                if inside != near {
                    continue;
                }
                for v in tri {
                    let at = *v as usize;
                    if map[at] == u32::MAX {
                        map[at] = m.positions.len() as u32;
                        let p = whole.positions[at];
                        m.positions.push(p);
                        m.normals.push(whole.normals[at]);
                        m.uvs.push([(at % side) as f32 / n as f32, (at / side) as f32 / n as f32]);
                        m.uvs1.push([p[0] / 3.0, p[2] / 3.0]);
                    }
                    m.indices.push(map[at]);
                }
            }
            let normal = if near || t.generator == 2 { detail.clone() } else { Texture::clamped(normal.clone()) };
            out.push(Part {
                name: name.into(),
                parent: None,
                object: None,
                mesh: m,
                material: material.clone(),
                textures: Textures { normal: Some(normal), ..shared.clone() },
            });
        }
        out
    }

    /// 色・粗さ・法線を焼く。UV は格子の番号に比例するので、中心ほど細かい。
    fn surface(&self, t: &Terrain, mesh_normals: &[[f32; 3]], side: usize) -> (Arc<Image>, Arc<Image>, Arc<Image>) {
        let w = TEXTURE as usize;
        let half = t.size_m * 0.5;
        let place = |i: usize| warp(t.focus, (i as f32 + 0.5) / w as f32 * 2.0 - 1.0) * half;
        let mut heights = vec![0.0f32; w * w];
        fill_rows(&mut heights, w, |j, row| {
            let z = place(j);
            for (i, h) in row.iter_mut().enumerate() {
                *h = self.terrain_height(place(i), z);
            }
        });
        // [色 4, 粗さ 4, 法線 4]
        let mut texels = vec![[0u8; 12]; w * w];
        let s = &t.surface;
        let [soil, rock, snow] = [s.soil, s.rock, s.snow_color].map(Vec3::from);
        fill_rows(&mut texels, w, |j, row| {
            let (j0, j1) = (j.saturating_sub(1), (j + 1).min(w - 1));
            let (z, dz) = (place(j), place(j1) - place(j0));
            for (i, out) in row.iter_mut().enumerate() {
                let (i0, i1) = (i.saturating_sub(1), (i + 1).min(w - 1));
                let (x, dx) = (place(i), place(i1) - place(i0));
                let y = heights[j * w + i];
                let (gx, gz) = ((heights[j * w + i1] - heights[j * w + i0]) / dx, (heights[j1 * w + i] - heights[j0 * w + i]) / dz);
                let n = Vec3::new(-gx, 1.0, -gz).normalize();
                let slope = n.y.acos().to_degrees();
                let broad = fbm(t.seed ^ 0x71, x / 37.0, z / 37.0, 4, 0.5, 0);
                let fine = fbm(t.seed ^ 0x83, x / 2.3, z / 2.3, 3, 0.6, 0);
                // 岩: 傾きで現れ、高さに沿った縞を持つ
                let cliff = smoothstep(s.rock_slope_deg - 7.0, s.rock_slope_deg + 7.0, slope + broad * 14.0 + fine * 7.0);
                let strata = perlin(t.seed ^ 0x97, y / 9.0 + broad * 2.0, broad * 3.0, 0);
                let stone = rock * (1.0 + 0.28 * strata + 0.30 * fine);
                let earth = soil * (1.0 + 0.35 * broad + 0.35 * fine);
                let ground = earth.lerp(stone, cliff);
                // 雪: 高いほど多く、急な所と風の当たる所には残らない
                let high = smoothstep(-60.0, 60.0, y - s.snow_line_m + broad * 40.0);
                let hold = 1.0 - smoothstep(s.rock_slope_deg - 4.0, s.rock_slope_deg + 16.0, slope + broad * 16.0 + fine * 9.0);
                let patch = smoothstep(-0.25, 0.10, s.snow * 1.6 - 0.95 + broad * 0.5 + fine * 0.25 + 0.35 * high);
                let cover = if s.snow <= 0.0 { 0.0 } else { patch * hold * high.max(0.15) };
                let white = snow * (1.0 + 0.035 * broad + 0.03 * fine);
                let c = ground.lerp(white, cover).clamp(Vec3::ZERO, Vec3::ONE);
                let r = (0.95 - 0.10 * cliff) * (1.0 - cover) + (0.72 + 0.12 * fine) * cover;
                out[..3].copy_from_slice(&srgb8(c.to_array()));
                out[3] = 255;
                out[5] = (r.clamp(0.05, 1.0) * 255.0) as u8;
                out[7] = 255;
                // 面の法線から見た、細かい起伏の向き
                let (fx, fz) = ((i as f32 + 0.5) / w as f32 * (side - 1) as f32, (j as f32 + 0.5) / w as f32 * (side - 1) as f32);
                let (a, b) = ((fx as usize).min(side - 2), (fz as usize).min(side - 2));
                let g = |a: usize, b: usize| Vec3::from(mesh_normals[b * side + a]);
                let (p, q) = (fx - a as f32, fz - b as f32);
                let m = g(a, b).lerp(g(a + 1, b), p).lerp(g(a, b + 1).lerp(g(a + 1, b + 1), p), q).normalize();
                let tangent = (Vec3::X - m * m.x).normalize();
                let up = m.cross(tangent);
                let v = Vec3::new(n.dot(tangent), n.dot(up), n.dot(m).max(0.05)).normalize();
                for (o, v) in out[8..11].iter_mut().zip(v.to_array()) {
                    *o = ((v * 0.5 + 0.5) * 255.0 + 0.5) as u8;
                }
                out[11] = 255;
            }
        });
        let pick = |k: usize| Arc::new(Image::new(TEXTURE, TEXTURE, texels.iter().flat_map(|t| t[k..k + 4].iter().copied()).collect()));
        (pick(0), pick(4), pick(8))
    }
}

/// -1〜1 を、中心ほど細かく配る。
fn warp(focus: f32, u: f32) -> f32 {
    focus * u + (1.0 - focus) * u * u * u
}
fn unwarp(focus: f32, x: f32) -> f32 {
    // 単調なので二分法で足りる
    let (mut a, mut b) = (-1.0f32, 1.0f32);
    for _ in 0..24 {
        let m = (a + b) * 0.5;
        if warp(focus, m) < x { a = m } else { b = m }
    }
    (a + b) * 0.5
}

/// 高さの配列 (繰り返し) から法線マップ。`relief` は 1 画素に対する高さの大きさ。
fn normal_map(size: usize, h: &[f32], relief: f32) -> Image {
    let mut rgba = vec![255u8; size * size * 4];
    for j in 0..size {
        for i in 0..size {
            let g = |i: usize, j: usize| h[j % size * size + i % size];
            let dx = (g(i + 1, j) - g(i + size - 1, j)) * relief;
            // 画像の上が +Y
            let dy = (g(i, j + size - 1) - g(i, j + 1)) * relief;
            let n = Vec3::new(-dx, -dy, 1.0).normalize();
            for (k, v) in n.to_array().into_iter().enumerate() {
                rgba[(j * size + i) * 4 + k] = ((v * 0.5 + 0.5) * 255.0 + 0.5) as u8;
            }
        }
    }
    Image::new(size as u32, size as u32, rgba)
}

/// 足元の雪や土の粒。3 m ごとに繰り返す。
fn grain(seed: u32) -> Image {
    const N: usize = 512;
    let mut h = vec![0.0f32; N * N];
    fill_rows(&mut h, N, |j, row| {
        for (i, v) in row.iter_mut().enumerate() {
            let (x, y) = (i as f32 / N as f32, j as f32 / N as f32);
            *v = fbm(seed ^ 0x3d, x * 5.0, y * 5.0, 6, 0.55, 5) + 0.12 * (unit(hash(seed ^ (j * N + i) as u32)) - 0.5);
        }
    });
    normal_map(N, &h, 7.0)
}

/// 舗装。横断は中央がわずかに高く、長さ 16 m ごとに同じ絵を繰り返す。
fn pavement(p: &Path, index: usize) -> Part {
    const ACROSS: usize = 8;
    const TILE: f32 = 16.0;
    let half = p.road.width_m * 0.5;
    let mut m = Mesh::default();
    let last = p.points.len() - 1;
    for (i, c) in p.points.iter().enumerate() {
        let (a, b) = (p.points[i.saturating_sub(1)], p.points[(i + 1).min(last)]);
        let d = Vec2::new(b.x - a.x, b.z - a.z).normalize_or(Vec2::Y);
        // 進む向きの右
        let right = Vec3::new(-d.y, 0.0, d.x);
        for k in 0..=ACROSS {
            let u = k as f32 / ACROSS as f32;
            let s = u * 2.0 - 1.0;
            m.positions.push((*c + right * s * half - Vec3::Y * s * s * 0.03).to_array());
            m.uvs.push([u, p.along[i] / TILE]);
        }
    }
    let w = ACROSS as u32 + 1;
    for i in 0..last as u32 {
        for k in 0..ACROSS as u32 {
            let a = i * w + k;
            m.indices.extend([a, a + 1, a + w + 1, a, a + w + 1, a + w]);
        }
    }
    m.compute_normals();
    let seed = 0x0a5f ^ index as u32;
    let (color, rough, normal) = asphalt(&p.road, seed, TILE);
    let wrap = |i| Texture { wrap: [crate::texture::Wrap::Clamp, crate::texture::Wrap::Repeat], ..Texture::new(Arc::new(i)) };
    Part {
        name: format!("道路 {}", index + 1),
        parent: None,
        object: None,
        mesh: m,
        material: Material { name: "舗装".into(), base_color: [1.0; 4], roughness: 1.0, ..Default::default() },
        textures: Textures {
            base_color: Some(wrap(color)),
            metallic_roughness: Some(wrap(rough)),
            normal: Some(Texture { strength: 0.6, ..wrap(normal) }),
            ..Default::default()
        },
    }
}

fn asphalt(road: &Road, seed: u32, tile: f32) -> (Image, Image, Image) {
    const W: usize = 1024;
    const H: usize = 2048;
    let (sx, sy) = (road.width_m / W as f32, tile / H as f32);
    let half = road.width_m * 0.5;
    let mut texels = vec![[0u8; 8]; W * H];
    let mut heights = vec![0.0f32; W * H];
    // 縦だけ繰り返せばよいので、横の周期は大きく取る
    let noise = |k: u32, x: f32, y: f32, scale: f32, oct: u32| {
        let period = (tile / scale).round().max(1.0);
        fbm(seed ^ k, x / scale, y / tile * period, oct, 0.55, period as i32)
    };
    let shade = |i: usize, j: usize| -> (Vec3, f32, f32) {
        let (x, y) = ((i as f32 + 0.5) * sx - half, (j as f32 + 0.5) * sy);
        let stone = unit(hash(seed ^ ((j * W + i) as u32).wrapping_mul(0x9e37_79b1)));
        let chip = noise(0x11, x, y, 0.05, 2);
        let large = noise(0x23, x, y, 2.0, 4);
        let mut c = Vec3::new(0.050, 0.051, 0.054) * (1.0 + 0.45 * chip + 0.35 * (stone - 0.5) + 0.35 * large);
        let mut r = 0.86 + 0.08 * chip;
        let mut h = chip * 0.5 + stone * 0.2;
        // 左右の車線のわだち
        let lane = (x.abs() - half * 0.5).abs();
        let track = 1.0 - smoothstep(0.18, 0.5, (lane - 0.75).abs() + large * 0.12);
        c *= 1.0 - 0.22 * track;
        r -= 0.14 * track;
        if road.markings {
            let wear = smoothstep(-0.55, 0.05, chip + large * 0.6 + 0.12);
            let edge = 1.0 - smoothstep(0.06, 0.075, (x.abs() - (half - 0.35)).abs());
            // 中央は 5 m の線と 3 m のすき間
            let dash = 1.0 - smoothstep(0.06, 0.075, x.abs());
            let dash = if y % 8.0 < 5.0 { dash } else { 0.0 };
            let paint = edge.max(dash) * wear;
            c = c.lerp(Vec3::new(0.72, 0.72, 0.68), paint);
            r = r * (1.0 - paint) + 0.55 * paint;
            h *= 1.0 - paint * 0.7;
        }
        if road.snow > 0.0 {
            // 雪は路肩と中央に残り、わだちでは溶けて濡れる
            let side = smoothstep(half - 1.5 * road.snow - 0.2, half, x.abs() + large * 0.5);
            let crown = (1.0 - smoothstep(0.1, 0.9, x.abs())) * 0.75;
            let amount = road.snow * (side * 1.6 + crown * 0.8 + 0.25) - track * 0.9 + large * 0.55 + chip * 0.18;
            let snow = smoothstep(0.30, 0.62, amount);
            let wet = road.snow * track * (1.0 - snow) * smoothstep(-0.2, 0.3, large + 0.15);
            c *= 1.0 - 0.45 * wet;
            r = r * (1.0 - wet) + 0.22 * wet;
            c = c.lerp(Vec3::new(0.80, 0.82, 0.86) * (1.0 + 0.06 * chip), snow);
            r = r * (1.0 - snow) + 0.75 * snow;
            h = h * (1.0 - snow - wet * 0.8 * (1.0 - snow)) + snow * (1.6 + 0.6 * chip);
        }
        (c, r, h)
    };
    fill_rows(&mut heights, W, |j, row| row.iter_mut().enumerate().for_each(|(i, h)| *h = shade(i, j).2));
    fill_rows(&mut texels, W, |j, row| {
        for (i, t) in row.iter_mut().enumerate() {
            let (c, r, _) = shade(i, j);
            t[..3].copy_from_slice(&srgb8(c.to_array()));
            t[3] = 255;
            t[5] = (r.clamp(0.05, 1.0) * 255.0) as u8;
            t[7] = 255;
        }
    });
    let mut normal = vec![255u8; W * H * 4];
    fill_rows(&mut normal, W * 4, |j, row| {
        for i in 0..W {
            let g = |i: usize, j: usize| heights[j % H * W + i.min(W - 1)];
            let dx = (g(i + 1, j) - g(i.saturating_sub(1), j)) * 0.9;
            let dy = (g(i, j + H - 1) - g(i, j + 1)) * 0.9;
            let n = Vec3::new(-dx, -dy, 1.0).normalize();
            for (k, v) in n.to_array().into_iter().enumerate() {
                row[i * 4 + k] = ((v * 0.5 + 0.5) * 255.0 + 0.5) as u8;
            }
        }
    });
    let pick = |k: usize| Image::new(W as u32, H as u32, texels.iter().flat_map(|t| t[k..k + 4].iter().copied()).collect());
    (pick(0), pick(4), Image::new(W as u32, H as u32, normal))
}

/// 種の違う乱数列。
pub(crate) fn stream(seed: u32, k: u32) -> Rng {
    Rng::new(hash(seed).wrapping_add(k.wrapping_mul(0x9e37_79b9)))
}
