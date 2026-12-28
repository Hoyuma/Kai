//! 空と環境光。大気の散乱を CPU で 1 回だけ解き、背景・環境光・反射・Cycles の環境を同じ 1 枚から作る (ADR 0013)。
//! 式と係数: S. Hillaire, "A Scalable and Production Ready Sky and Atmosphere Rendering Technique" (2020) の表 1 と式 5〜11。
//! split-sum: B. Karis, "Real Shading in Unreal Engine 4" (2013)。

use crate::GeomError;
use crate::texture::fill_rows;
use glam::{DVec3, Vec3};
use std::f32::consts::{PI, TAU};

/// 大気の外での太陽の放射照度 (kW/m²)。輝度の重みで 1.361 にそろえた。
/// 散乱は 680 / 550 / 440 nm で解くので、sRGB の 3 色に直す係数を含む (docs/research/light-and-material.md)。
/// 波長の -3 乗で変わる空の光と、変わらない直達光とでは、係数が違う。
pub const SOLAR: DVec3 = DVec3::new(1.4486, 1.3391, 1.3228);
pub const SOLAR_SKY: DVec3 = DVec3::new(1.7124, 1.3632, 1.3100);
const GROUND: f64 = 6360.0;
const TOP: f64 = 6460.0;
const RAYLEIGH: DVec3 = DVec3::new(5.802e-3, 13.558e-3, 33.1e-3);
const MIE_SCATTER: f64 = 3.996e-3;
const MIE_ABSORB: f64 = 4.40e-3;
const OZONE: DVec3 = DVec3::new(0.650e-3, 1.881e-3, 0.085e-3);
const MIE_G: f64 = 0.8;
/// 太陽の見かけの半径 (rad)
pub const SUN_RADIUS: f32 = 0.004_65;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sky {
    pub sun_elevation_deg: f32,
    pub sun_azimuth_deg: f32,
    /// 細かい塵の量。1 が澄んだ標準の大気
    pub aerosol: f32,
    pub ground_albedo: [f32; 3],
    pub altitude_m: f32,
}

/// 全周の放射輝度 (kW/m²/sr)。正距円筒で、上が天頂。`u = atan2(z, x) / 2π + 0.5` (Blender の環境テクスチャと同じ向き)。
#[derive(Debug, Clone, PartialEq)]
pub struct EnvMap {
    pub width: usize,
    pub height: usize,
    pub data: Vec<[f32; 3]>,
}

/// 太陽の向きと、地上に届く直達光 (光に垂直な面での放射照度)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sun {
    /// 太陽へ向かう向き
    pub direction: [f32; 3],
    pub irradiance: [f32; 3],
}

/// 方位は 0 度が +Z、90 度が +X。
pub fn sun_direction(elevation_deg: f32, azimuth_deg: f32) -> Vec3 {
    let (e, a) = (elevation_deg.to_radians(), azimuth_deg.to_radians());
    Vec3::new(a.sin() * e.cos(), e.sin(), a.cos() * e.cos())
}

/// 緯度・日付・太陽時から、太陽の高度と方位 (度)。北半球で正午の太陽が +Z (南) に来る。
pub fn sun_at(latitude_deg: f32, day_of_year: u32, hour: f32) -> [f32; 2] {
    let decl = -23.44f32.to_radians() * (TAU / 365.0 * (day_of_year as f32 + 10.0)).cos();
    let (lat, h) = (latitude_deg.to_radians(), ((hour - 12.0) * 15.0).to_radians());
    let up = lat.sin() * decl.sin() + lat.cos() * decl.cos() * h.cos();
    // 南と西の成分。午前は東 (+X)
    let south = lat.sin() * decl.cos() * h.cos() - lat.cos() * decl.sin();
    let west = decl.cos() * h.sin();
    [up.clamp(-1.0, 1.0).asin().to_degrees(), (-west).atan2(south).to_degrees()]
}

struct Medium {
    scatter_r: DVec3,
    scatter_m: f64,
    extinction: DVec3,
}

fn medium(h: f64, aerosol: f64) -> Medium {
    let (r, m) = ((-h / 8.0).exp(), (-h / 1.2).exp() * aerosol);
    let o = (1.0 - (h - 25.0).abs() / 15.0).max(0.0);
    Medium {
        scatter_r: RAYLEIGH * r,
        scatter_m: MIE_SCATTER * m,
        extinction: RAYLEIGH * r + DVec3::splat((MIE_SCATTER + MIE_ABSORB) * m) + OZONE * o,
    }
}

/// 球との交点までの距離 (手前から見て奥)。
fn exit(r: f64, mu: f64, sphere: f64) -> f64 {
    -r * mu + (r * r * (mu * mu - 1.0) + sphere * sphere).max(0.0).sqrt()
}
fn hits_ground(r: f64, mu: f64) -> bool {
    mu < 0.0 && r * r * (mu * mu - 1.0) + GROUND * GROUND >= 0.0
}
fn ground_distance(r: f64, mu: f64) -> f64 {
    -r * mu - (r * r * (mu * mu - 1.0) + GROUND * GROUND).max(0.0).sqrt()
}

/// 大気の外までの透過率の表。
struct Transmittance {
    data: Vec<DVec3>,
    aerosol: f64,
}
const TW: usize = 256;
const TH: usize = 64;

impl Transmittance {
    fn new(aerosol: f64) -> Self {
        let mut data = vec![DVec3::ONE; TW * TH];
        let edge = (TOP * TOP - GROUND * GROUND).sqrt();
        fill_rows(&mut data, TW, |j, row| {
            let rho = edge * j as f64 / (TH - 1) as f64;
            let r = (rho * rho + GROUND * GROUND).sqrt();
            for (i, v) in row.iter_mut().enumerate() {
                let (near, far) = (TOP - r, rho + edge);
                let d = near + (far - near) * i as f64 / (TW - 1) as f64;
                let mu = if d < 1.0e-9 { 1.0 } else { ((edge * edge - rho * rho - d * d) / (2.0 * r * d)).clamp(-1.0, 1.0) };
                let mut depth = DVec3::ZERO;
                const N: usize = 64;
                for k in 0..N {
                    let t = d * (k as f64 + 0.5) / N as f64;
                    let h = (r * r + t * t + 2.0 * r * mu * t).sqrt() - GROUND;
                    depth += medium(h, aerosol).extinction * (d / N as f64);
                }
                *v = (-depth).exp();
            }
        });
        Self { data, aerosol }
    }

    /// 地面に隠れる向きなら 0。
    fn get(&self, r: f64, mu: f64) -> DVec3 {
        if hits_ground(r, mu) {
            return DVec3::ZERO;
        }
        let edge = (TOP * TOP - GROUND * GROUND).sqrt();
        let rho = (r * r - GROUND * GROUND).max(0.0).sqrt();
        let (near, far) = (TOP - r, rho + edge);
        let u = ((exit(r, mu, TOP) - near) / (far - near).max(1.0e-9)).clamp(0.0, 1.0) * (TW - 1) as f64;
        let v = (rho / edge).clamp(0.0, 1.0) * (TH - 1) as f64;
        let (i, j) = ((u as usize).min(TW - 2), (v as usize).min(TH - 2));
        let (a, b) = (u - i as f64, v - j as f64);
        let g = |i: usize, j: usize| self.data[j * TW + i];
        g(i, j).lerp(g(i + 1, j), a).lerp(g(i, j + 1).lerp(g(i + 1, j + 1), a), b)
    }
}

/// 2 回目以降の散乱をまとめた係数 Ψ (式 10)。高さと太陽の天頂角の表。
struct Multi(Vec<DVec3>);
const MS: usize = 32;

impl Multi {
    fn new(t: &Transmittance, albedo: DVec3) -> Self {
        let mut data = vec![DVec3::ZERO; MS * MS];
        fill_rows(&mut data, MS, |j, row| {
            let r = GROUND + 1.0e-3 + (TOP - GROUND - 2.0e-3) * j as f64 / (MS - 1) as f64;
            for (i, v) in row.iter_mut().enumerate() {
                let mu_s = i as f64 / (MS - 1) as f64 * 2.0 - 1.0;
                let sun = DVec3::new((1.0 - mu_s * mu_s).max(0.0).sqrt(), mu_s, 0.0);
                let (mut second, mut f) = (DVec3::ZERO, DVec3::ZERO);
                const N: usize = 64;
                for k in 0..N {
                    // 球面に一様に散らした向き
                    let y = 1.0 - (k as f64 + 0.5) / N as f64 * 2.0;
                    let phi = k as f64 * 2.399_963_229_728_653;
                    let s = (1.0 - y * y).sqrt();
                    let d = DVec3::new(s * phi.cos(), y, s * phi.sin());
                    let (l, m, bounce) = march(t, None, r, d, sun, albedo, 20);
                    second += (l + bounce) / N as f64;
                    f += m / N as f64;
                }
                *v = second / (DVec3::ONE - f);
            }
        });
        Self(data)
    }
    fn get(&self, h: f64, mu_s: f64) -> DVec3 {
        let u = (mu_s * 0.5 + 0.5).clamp(0.0, 1.0) * (MS - 1) as f64;
        let v = (h / (TOP - GROUND)).clamp(0.0, 1.0) * (MS - 1) as f64;
        let (i, j) = ((u as usize).min(MS - 2), (v as usize).min(MS - 2));
        let (a, b) = (u - i as f64, v - j as f64);
        let g = |i: usize, j: usize| self.0[j * MS + i];
        g(i, j).lerp(g(i + 1, j), a).lerp(g(i, j + 1).lerp(g(i + 1, j + 1), a), b)
    }
}

/// 高さ `r` から `d` の向きへ進み、(空気が散らした光, 散乱の割合, 地面で跳ね返った光) を返す。太陽の放射照度は 1。
/// `multi` が無いときは表を作るための計算で、位相関数を等方にする。
fn march(t: &Transmittance, multi: Option<&Multi>, r: f64, d: DVec3, sun: DVec3, albedo: DVec3, steps: usize) -> (DVec3, DVec3, DVec3) {
    let mu = d.y;
    let ground = hits_ground(r, mu);
    let end = if ground { ground_distance(r, mu) } else { exit(r, mu, TOP) };
    let nu = d.dot(sun);
    let iso = 0.25 / std::f64::consts::PI;
    let (pr, pm) = if multi.is_some() {
        let g2 = MIE_G * MIE_G;
        let c = 3.0 / (8.0 * std::f64::consts::PI);
        (0.5 * c * (1.0 + nu * nu), c * (1.0 - g2) * (1.0 + nu * nu) / ((2.0 + g2) * (1.0 + g2 - 2.0 * MIE_G * nu).powf(1.5)))
    } else {
        (iso, iso)
    };
    let (mut l, mut f, mut through) = (DVec3::ZERO, DVec3::ZERO, DVec3::ONE);
    let mut from = 0.0;
    for k in 0..steps {
        // 近くほど濃いので、手前を細かく刻む
        let x = (k + 1) as f64 / steps as f64;
        let to = end * x * x;
        let (dt, s) = (to - from, from + (to - from) * 0.5);
        from = to;
        let p = DVec3::new(0.0, r, 0.0) + d * s;
        let pr_len = p.length();
        let m = medium(pr_len - GROUND, t.aerosol);
        let mu_s = p.dot(sun) / pr_len;
        let light = t.get(pr_len, mu_s);
        let mie = DVec3::splat(m.scatter_m);
        let mut source = (m.scatter_r * pr + mie * pm) * light;
        if let Some(ms) = multi {
            source += (m.scatter_r + mie) * ms.get(pr_len - GROUND, mu_s);
        }
        // 区間の中を解析的に積分する (明るさが発散しない)
        let step = (-m.extinction * dt).exp();
        let weight = (DVec3::ONE - step) / m.extinction.max(DVec3::splat(1.0e-12));
        l += through * source * weight;
        f += through * (m.scatter_r + mie) * weight;
        through *= step;
    }
    let mut bounce = DVec3::ZERO;
    if ground {
        let p = (DVec3::new(0.0, r, 0.0) + d * end).normalize();
        let mu_s = p.dot(sun).max(0.0);
        bounce = through * albedo / std::f64::consts::PI * mu_s * t.get(GROUND + 1.0e-6, mu_s);
    }
    (l, f, bounce)
}

impl Sky {
    pub fn check(&self) -> Result<(), GeomError> {
        let bad = |m: &str| Err(GeomError::new("invalid_argument", m));
        if !(-10.0..=90.0).contains(&self.sun_elevation_deg) || !(-360.0..=360.0).contains(&self.sun_azimuth_deg) {
            return bad("太陽の高度は -10〜90 度、方位は ±360 度以内で指定してください");
        }
        if !(0.0..=20.0).contains(&self.aerosol) || !(0.0..=8000.0).contains(&self.altitude_m) {
            return bad("塵の量は 0〜20、標高は 0〜8000 m で指定してください");
        }
        if !self.ground_albedo.iter().all(|v| (0.0..=1.0).contains(v)) {
            return bad("地面の反射率は 0〜1 で指定してください");
        }
        Ok(())
    }

    /// `width` × `width / 2` の空と、太陽。円盤は空に含めない (直接光として別に足す)。
    pub fn compute(&self, width: usize) -> (EnvMap, Sun) {
        let height = width / 2;
        let t = Transmittance::new(self.aerosol.into());
        let albedo = Vec3::from(self.ground_albedo).as_dvec3();
        let multi = Multi::new(&t, albedo);
        let sun = sun_direction(self.sun_elevation_deg, self.sun_azimuth_deg);
        let s = sun.as_dvec3().normalize();
        let r = GROUND + f64::from(self.altitude_m).max(1.0) / 1000.0;
        let mut data = vec![[0.0f32; 3]; width * height];
        fill_rows(&mut data, width, |j, row| {
            for (i, v) in row.iter_mut().enumerate() {
                let d = direction((i as f32 + 0.5) / width as f32, (j as f32 + 0.5) / height as f32).as_dvec3();
                let (l, _, bounce) = march(&t, Some(&multi), r, d, s, albedo, 40);
                *v = (l * SOLAR_SKY + bounce * SOLAR).as_vec3().max(Vec3::ZERO).to_array();
            }
        });
        let mut env = EnvMap { width, height, data };
        // 下半分の地面にも、空からの光を足す
        let sky = Vec3::from(env.irradiance_up()) * Vec3::from(self.ground_albedo) / PI;
        for j in height / 2..height {
            let down = -direction(0.0, (j as f32 + 0.5) / height as f32).y;
            let clear = t.get(r, f64::from(down)).as_vec3();
            // 地平線の近くは空気の層が厚く、地面の色が届きにくい
            let k = clear * crate::noise::smoothstep(0.0, 0.08, down);
            for v in &mut env.data[j * width..(j + 1) * width] {
                *v = (Vec3::from(*v) + sky * k).to_array();
            }
        }
        let mu = s.y;
        let direct = (t.get(r, mu) * SOLAR).as_vec3();
        (env, Sun { direction: sun.to_array(), irradiance: direct.to_array() })
    }
}

/// 画像の座標 (0〜1) から向き。
pub fn direction(u: f32, v: f32) -> Vec3 {
    let (theta, phi) = (v * PI, (u - 0.5) * TAU);
    Vec3::new(theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin())
}

/// 環境光を材質に当てるための、前計算した値。
#[derive(Debug, Clone, PartialEq)]
pub struct Lighting {
    /// 拡散: 放射照度 / π の球面調和 (9 係数)。`shade_sh` で評価する
    pub sh: [[f32; 3]; 9],
    /// 反射: 粗さ 0〜1 を等分した段
    pub specular: Vec<EnvMap>,
}

impl EnvMap {
    /// 全周の Radiance HDR を読む。
    pub fn read_hdr(bytes: &[u8], max_width: u32) -> Result<Self, GeomError> {
        let r = image::codecs::hdr::HdrDecoder::new(std::io::Cursor::new(bytes)).map_err(|e| bad_hdr(e.to_string()))?;
        let m = r.metadata();
        // 展開する前に大きさを確かめる
        if m.width == 0 || m.width > max_width || m.width != m.height * 2 {
            return Err(GeomError::new(
                "limit_exceeded",
                format!("HDRI は幅 {max_width} px までの、横縦 2:1 の全周画像にしてください ({} × {})", m.width, m.height),
            ));
        }
        let (width, height, data) = read_hdr_pixels(bytes)?;
        Ok(Self { width, height, data })
    }

    /// Radiance HDR で書く (圧縮なし。相対誤差は 1% 未満)。
    pub fn write_hdr(&self) -> Vec<u8> {
        let mut out = format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {} +X {}\n", self.height, self.width).into_bytes();
        for c in &self.data {
            let m = c[0].max(c[1]).max(c[2]);
            if m < 1.0e-32 {
                out.extend([0; 4]);
                continue;
            }
            let e = m.log2().floor() as i32 + 1;
            let scale = 256.0 / 2f32.powi(e);
            out.extend(c.map(|v| (v * scale) as u8));
            out.push((e + 128) as u8);
        }
        out
    }

    pub fn scaled(&self, k: f32) -> Self {
        Self { data: self.data.iter().map(|c| c.map(|v| v * k)).collect(), ..*self }
    }

    /// 鉛直軸の周りに回す。
    pub fn rotated(&self, degrees: f32) -> Self {
        let shift = (degrees / 360.0 * self.width as f32).round() as i64;
        let mut data = self.data.clone();
        for row in data.chunks_mut(self.width) {
            row.rotate_right(shift.rem_euclid(self.width as i64) as usize);
        }
        Self { data, ..*self }
    }

    /// 半分の大きさにする。明るさの平均は変えない。
    fn half(&self) -> Self {
        let (w, h) = (self.width / 2, self.height / 2);
        let data = (0..w * h)
            .map(|k| {
                let (i, j) = (k % w * 2, k / w * 2);
                let g = |i: usize, j: usize| Vec3::from(self.data[j * self.width + i]);
                ((g(i, j) + g(i + 1, j) + g(i, j + 1) + g(i + 1, j + 1)) * 0.25).to_array()
            })
            .collect();
        Self { width: w, height: h, data }
    }

    pub fn fit(&self, width: usize) -> Self {
        let mut e = self.clone();
        while e.width > width && e.width.is_multiple_of(2) && e.height.is_multiple_of(2) {
            e = e.half();
        }
        e
    }

    pub fn sample(&self, d: Vec3) -> Vec3 {
        let u = d.z.atan2(d.x) / TAU + 0.5;
        let v = d.y.clamp(-1.0, 1.0).acos() / PI;
        let (x, y) = (u * self.width as f32 - 0.5, (v * self.height as f32 - 0.5).clamp(0.0, self.height as f32 - 1.0));
        let (i, j) = (x.floor(), y.floor());
        let (a, b) = (x - i, y - j);
        let g = |i: i64, j: i64| {
            Vec3::from(self.data[(j.min(self.height as i64 - 1) as usize) * self.width + i.rem_euclid(self.width as i64) as usize])
        };
        let (i, j) = (i as i64, j as i64);
        g(i, j).lerp(g(i + 1, j), a).lerp(g(i, j + 1).lerp(g(i + 1, j + 1), a), b)
    }

    fn texels(&self) -> impl Iterator<Item = (Vec3, Vec3, f32)> + '_ {
        let (w, h) = (self.width, self.height);
        (0..h).flat_map(move |j| {
            let (a, b) = (j as f32 / h as f32 * PI, (j + 1) as f32 / h as f32 * PI);
            let solid = (a.cos() - b.cos()) * TAU / w as f32;
            (0..w).map(move |i| {
                (direction((i as f32 + 0.5) / w as f32, (j as f32 + 0.5) / h as f32), Vec3::from(self.data[j * w + i]), solid)
            })
        })
    }

    /// 上を向いた面が受ける放射照度。
    pub fn irradiance_up(&self) -> [f32; 3] {
        self.texels().filter(|t| t.0.y > 0.0).fold(Vec3::ZERO, |s, (d, l, w)| s + l * d.y * w).to_array()
    }

    /// 環境光の前計算。`steps` は粗さの段の数。
    pub fn lighting(&self, steps: usize) -> Lighting {
        let small = self.fit(256);
        let mut sh = [Vec3::ZERO; 9];
        for (d, l, w) in small.texels() {
            for (c, b) in sh.iter_mut().zip(sh_basis(d)) {
                *c += l * b * w;
            }
        }
        // 余弦のたたみ込み (Ramamoorthi & Hanrahan 2001) を π で割ったもの
        let band = [1.0, 2.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 0.25, 0.25, 0.25, 0.25, 0.25];
        let sh = std::array::from_fn(|i| (sh[i] * band[i]).to_array());
        let mut mips = vec![self.fit(1024)];
        while mips.last().expect("one").width > 8 {
            let next = mips.last().expect("one").half();
            mips.push(next);
        }
        let first = self.fit(512);
        let mut specular = vec![first];
        for k in 1..steps {
            let width = (256usize >> (k - 1)).max(16);
            specular.push(prefilter(&mips, k as f32 / (steps - 1) as f32, width));
        }
        Lighting { sh, specular }
    }
}

fn sh_basis(d: Vec3) -> [f32; 9] {
    let (x, y, z) = (d.x, d.y, d.z);
    [
        0.282_095,
        0.488_603 * y,
        0.488_603 * z,
        0.488_603 * x,
        1.092_548 * x * y,
        1.092_548 * y * z,
        0.315_392 * (3.0 * z * z - 1.0),
        1.092_548 * x * z,
        0.546_274 * (x * x - y * y),
    ]
}

/// 向き `n` の面に届く環境光 (放射照度 / π)。
pub fn shade_sh(sh: &[[f32; 3]; 9], n: Vec3) -> Vec3 {
    sh.iter().zip(sh_basis(n)).fold(Vec3::ZERO, |s, (c, b)| s + Vec3::from(*c) * b).max(Vec3::ZERO)
}

fn hammersley(i: u32, n: u32) -> (f32, f32) {
    (i as f32 / n as f32, i.reverse_bits() as f32 * 2.328_306_4e-10)
}

/// GGX で選んだ半ベクトル (接空間、Z が法線)。
fn ggx(x: f32, y: f32, a: f32) -> Vec3 {
    let c = ((1.0 - y) / (1.0 + (a * a - 1.0) * y)).max(0.0).sqrt();
    let s = (1.0 - c * c).max(0.0).sqrt();
    Vec3::new(s * (x * TAU).cos(), s * (x * TAU).sin(), c)
}

/// n = v = r と置いた、GGX でのぼかし (split-sum の 1 つ目)。広がりに合った粗い段を読み、少ない標本でざらつきを抑える。
fn prefilter(mips: &[EnvMap], roughness: f32, width: usize) -> EnvMap {
    const N: u32 = 64;
    let a = (roughness * roughness).max(1.0e-3);
    let height = width / 2;
    let base = &mips[0];
    let texel = 4.0 * PI / (base.width * base.height) as f32;
    let samples: Vec<(Vec3, f32, f32)> = (0..N)
        .filter_map(|i| {
            let (x, y) = hammersley(i, N);
            let h = ggx(x, y, a);
            let l = Vec3::new(2.0 * h.z * h.x, 2.0 * h.z * h.y, 2.0 * h.z * h.z - 1.0);
            let d = a * a / (PI * (h.z * h.z * (a * a - 1.0) + 1.0).powi(2));
            // v = n なので、選ぶ確率は D / 4
            let solid = 1.0 / (N as f32 * d * 0.25 + 1.0e-6);
            (l.z > 0.0).then(|| (l, l.z, (0.5 * (solid / texel).log2() + 1.0).clamp(0.0, (mips.len() - 1) as f32)))
        })
        .collect();
    let mut data = vec![[0.0; 3]; width * height];
    fill_rows(&mut data, width, |j, row| {
        for (i, v) in row.iter_mut().enumerate() {
            let n = direction((i as f32 + 0.5) / width as f32, (j as f32 + 0.5) / height as f32);
            let (t, b) = n.any_orthonormal_pair();
            let (mut sum, mut weight) = (Vec3::ZERO, 0.0);
            for (l, w, lod) in &samples {
                let d = t * l.x + b * l.y + n * l.z;
                let k = (*lod as usize).min(mips.len() - 1);
                let c = mips[k].sample(d).lerp(mips[(k + 1).min(mips.len() - 1)].sample(d), lod - k as f32);
                sum += c * *w;
                weight += w;
            }
            *v = (sum / weight.max(1.0e-6)).to_array();
        }
    });
    EnvMap { width, height, data }
}

/// split-sum の 2 つ目。横が n·v、縦が粗さ。[f0 に掛ける値, 足す値]。
pub fn brdf_table(size: usize) -> Vec<[f32; 2]> {
    const N: u32 = 256;
    let mut data = vec![[0.0; 2]; size * size];
    fill_rows(&mut data, size, |j, row| {
        let rough = (j as f32 + 0.5) / size as f32;
        let a = (rough * rough).max(1.0e-3);
        for (i, v) in row.iter_mut().enumerate() {
            let nv = (i as f32 + 0.5) / size as f32;
            let view = Vec3::new((1.0 - nv * nv).sqrt(), 0.0, nv);
            let mut s = [0.0f32; 2];
            for k in 0..N {
                let (x, y) = hammersley(k, N);
                let h = ggx(x, y, a);
                let vh = view.dot(h).max(0.0);
                let nl = 2.0 * vh * h.z - nv;
                if nl <= 0.0 {
                    continue;
                }
                // 高さの相関を含む Smith。シェーダーの直接光と同じ式
                let g = 0.5 / (nl * (nv * nv * (1.0 - a * a) + a * a).sqrt() + nv * (nl * nl * (1.0 - a * a) + a * a).sqrt());
                let w = 4.0 * g * nl * vh / h.z.max(1.0e-6);
                let f = (1.0 - vh).powi(5);
                s[0] += (1.0 - f) * w;
                s[1] += f * w;
            }
            *v = s.map(|x| x / N as f32);
        }
    });
    data
}

fn bad_hdr(e: String) -> GeomError {
    GeomError::new("invalid_file", format!("HDR 画像を読めません: {e}"))
}

/// Radiance HDR の画素 (幅, 高さ, 線形 RGB)。
pub fn read_hdr_pixels(bytes: &[u8]) -> Result<(usize, usize, Vec<[f32; 3]>), GeomError> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Hdr).map_err(|e| bad_hdr(e.to_string()))?.into_rgb32f();
    let data: Vec<[f32; 3]> = img.pixels().map(|p| p.0).collect();
    if data.iter().flatten().any(|v| !v.is_finite() || *v < 0.0) {
        return Err(bad_hdr("明るさに異常な数値があります".into()));
    }
    Ok((img.width() as usize, img.height() as usize, data))
}
