//! 再現できる乱数とノイズ。整数のハッシュと四則演算だけで作り、数学ライブラリの違いに左右されない (INV-014)。

/// 32 ビットのハッシュ (murmur3 の仕上げ)。
pub fn hash(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^ (h >> 16)
}

fn at(seed: u32, x: i32, y: i32) -> u32 {
    hash(seed ^ hash((x as u32).wrapping_mul(0x9e37_79b1) ^ hash((y as u32).wrapping_mul(0x85eb_ca77))))
}

/// 0 以上 1 未満。
pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / 16_777_216.0
}

/// 並びが seed だけで決まる乱数。
pub struct Rng(u32, u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(hash(seed ^ 0x5bd1_e995), 0)
    }
    pub fn unit(&mut self) -> f32 {
        self.1 = self.1.wrapping_add(1);
        unit(hash(self.0 ^ self.1.wrapping_mul(0x9e37_79b9)))
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }
    /// 円周上の一様な点 (cos, sin)。三角関数を使わない。
    pub fn circle(&mut self) -> [f32; 2] {
        loop {
            let (x, y) = (self.range(-1.0, 1.0), self.range(-1.0, 1.0));
            let d = x * x + y * y;
            if (0.01..=1.0).contains(&d) {
                let l = d.sqrt();
                return [x / l, y / l];
            }
        }
    }
}

const GRAD: [[f32; 2]; 8] = [
    [1.0, 0.0],
    [-1.0, 0.0],
    [0.0, 1.0],
    [0.0, -1.0],
    [0.707_106_77, 0.707_106_77],
    [-0.707_106_77, 0.707_106_77],
    [0.707_106_77, -0.707_106_77],
    [-0.707_106_77, -0.707_106_77],
];

/// 勾配ノイズ。およそ -1〜1。`period` が 0 でなければ、その格子数で繰り返す。
pub fn perlin(seed: u32, x: f32, y: f32, period: i32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (ix, iy) = (fx as i32, fy as i32);
    let (u, v) = (x - fx, y - fy);
    let wrap = |i: i32| if period > 0 { i.rem_euclid(period) } else { i };
    let g = |dx: i32, dy: i32| {
        let [a, b] = GRAD[(at(seed, wrap(ix + dx), wrap(iy + dy)) & 7) as usize];
        a * (u - dx as f32) + b * (v - dy as f32)
    };
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (a, b) = (fade(u), fade(v));
    let top = g(0, 0) + (g(1, 0) - g(0, 0)) * a;
    let low = g(0, 1) + (g(1, 1) - g(0, 1)) * a;
    (top + (low - top) * b) * 1.5
}

/// 細かさを 2 倍ずつ変えて重ねる。
pub fn fbm(seed: u32, x: f32, y: f32, octaves: u32, gain: f32, period: i32) -> f32 {
    let (mut sum, mut amp, mut norm, mut f) = (0.0, 1.0, 0.0, 1.0);
    for o in 0..octaves {
        sum += amp * perlin(seed.wrapping_add(o * 1013), x * f, y * f, period * f as i32);
        norm += amp;
        amp *= gain;
        f *= 2.0;
    }
    sum / norm
}

/// 尾根の立つノイズ (0〜1)。高い所ほど細かい起伏を足し、谷はなめらかに残す。
pub fn ridged(seed: u32, x: f32, y: f32, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut norm, mut f, mut weight) = (0.0, 1.0, 0.0, 1.0, 1.0f32);
    for o in 0..octaves {
        let r = 1.0 - perlin(seed.wrapping_add(o * 733), x * f, y * f, 0).abs();
        let r = r * r * weight;
        weight = (r * 2.0).clamp(0.0, 1.0);
        sum += amp * r;
        norm += amp;
        amp *= 0.5;
        // 2 からずらして、格子の跡が重なるのを避ける
        f *= 2.03;
    }
    sum / norm
}

pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
