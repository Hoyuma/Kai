//! 平面への接触で焼いた跡と飛散 (ADR 0049)。再生順には依存しない。
use crate::{GeomError, Material, Model, Primitive, noise::Rng};
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Snow,
    Powder,
    Sand,
    Soil,
}

/// 形状と速度は世界座標。normal は押す前の基準面の上向き単位法線。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Impact {
    pub time_s: f32,
    pub point_m: [f32; 3],
    pub normal: [f32; 3],
    pub speed_m_s: f32,
    pub depth_m: f32,
    pub radius_m: f32,
    pub seed: u32,
    pub wind_m_s: [f32; 3],
    pub particles: u32,
    pub preset: Preset,
}

impl Impact {
    pub fn check(&self) -> Result<(), GeomError> {
        let n = Vec3::from(self.normal);
        if !(0.0..=86400.0).contains(&self.time_s)
            || !self.point_m.iter().all(|x| (-1e5..=1e5).contains(x))
            || !n.is_finite()
            || (n.length() - 1.).abs() > 1e-5
            || n.y < 0.3
            || !(0.0..=100.).contains(&self.speed_m_s)
            || !(0.0..=0.2).contains(&self.depth_m)
            || !(0.02..=2.).contains(&self.radius_m)
            || !self.wind_m_s.iter().all(|x| (-30.0..=30.).contains(x))
            || self.particles > 128
        {
            return Err(GeomError::new("invalid_argument", "接触の位置・法線・時刻・速度・跡・風・粒数を確認してください"));
        }
        Ok(())
    }

    /// 高さとその法線を同じ断面から得る。地形の部品を分けた境界でも一致する。
    fn mark(&self, position: Vec3) -> Option<(f32, Vec3)> {
        let d = position - Vec3::from(self.point_m);
        let r2 = self.radius_m * self.radius_m;
        let q = d.length_squared() / r2;
        if q >= 1. {
            return None;
        }
        // 半径の 6 割までが凹み。縁の高さは圧縮しやすい雪で小さくする。
        // 境目と外周で高さと微分がともに 0。体積の保存は仮定しない。
        const PIT: f32 = 0.36;
        let (h, dh) = if q < PIT {
            let a = 1. - q / PIT;
            (-a * a, 2. * a / PIT)
        } else {
            let rim = match self.preset {
                Preset::Snow | Preset::Powder => 0.08,
                Preset::Sand => 0.24,
                Preset::Soil => 0.16,
            };
            let t = (q - PIT) / (1. - PIT);
            let b = 4. * t * (1. - t);
            (rim * b * b, 8. * rim * b * (1. - 2. * t) / (1. - PIT))
        };
        // XZ は変えない。法線距離を高さに換算し、地表の勾配に dh/dq × dq/d(x,z) を加える。
        let n = Vec3::from(self.normal);
        let depth = self.depth_m / n.y;
        let base = n / n.y;
        let gradient = (d - base * d.y) * (2. * depth * dh / r2);
        Some((depth * h, (base - gradient).normalize()))
    }
}

pub(crate) fn displacement(p: Vec3, active: &[&Impact]) -> (f32, Option<Vec3>) {
    let mut offset = 0.0_f32;
    let mut n = None;
    for impact in active {
        if let Some((h, normal)) = impact.mark(p)
            && (h < offset.min(0.) || (offset >= 0. && h > offset))
        {
            offset = h;
            n = Some(normal);
        }
    }
    (offset, n)
}

/// 未変形の地形（平地か一定斜面・道路なし）の複製に、指定時刻までの跡を付ける。
/// 同じ場所を再び押しても加算しない。凹みの中に別の跡の縁を盛らない。
pub fn deform(model: &mut Model, impacts: &[Impact], time_s: f32) -> bool {
    let active: Vec<_> = impacts.iter().filter(|i| i.depth_m > 0. && i.time_s <= time_s).collect();
    if active.is_empty() {
        return false;
    }
    let mut changed = false;
    for part in &mut model.parts {
        for (p, n) in part.mesh.positions.iter_mut().zip(&mut part.mesh.normals) {
            let (offset, normal) = displacement(Vec3::from(*p), &active);
            if let Some(normal) = normal {
                *n = normal.into();
            }
            if offset != 0. {
                p[1] += offset;
                changed = true;
            }
        }
    }
    changed
}

/// 半径 1 m の粒を共有して配置する。色と粗さは地形に近い仮定値。
pub fn grain(preset: Preset) -> Model {
    let (name, base_color) = match preset {
        Preset::Snow | Preset::Powder => ("雪粒", [0.86, 0.88, 0.91, 1.]),
        Preset::Sand => ("砂粒", [0.48, 0.32, 0.14, 1.]),
        Preset::Soil => ("土の粒", [0.10, 0.07, 0.04, 1.]),
    };
    let material = Material { name: name.into(), base_color, roughness: 0.9, ..Default::default() };
    let parts = Primitive::Sphere { radius: 1., segments: 8 }.parts(&material).expect("固定の粒の寸法");
    Model { parts, warnings: vec![] }
}

/// 各粒の放出速度と半径は同じ seed から毎回同じ順に生成する。
/// 速度に比例する抵抗と一定風で近似。元の平面に戻った粒は消える。
pub fn particles(impact: &Impact, time_s: f32, gravity_m_s2: f32) -> Vec<Mat4> {
    launched(impact, time_s, gravity_m_s2).map(|(_, m)| m).collect()
}

/// 生きている粒だけを放出番号とともに返す。番号は一つの固定した接触の中で有効。
pub fn launched(impact: &Impact, time_s: f32, gravity_m_s2: f32) -> impl Iterator<Item = (u32, Mat4)> {
    let age = time_s - impact.time_s;
    let count = if (0.0..2.).contains(&age) && impact.speed_m_s > 0. { impact.particles } else { 0 };
    let n = Vec3::from(impact.normal);
    let u = n.cross(Vec3::Z).normalize();
    let v = n.cross(u);
    let origin = Vec3::from(impact.point_m);
    // τ（秒）、粒の代表半径（m）、衝撃からの放出速度倍率。実測した物性値ではない。
    let (tau, size, factor) = match impact.preset {
        Preset::Snow => (0.22, 0.004, 1.7),
        Preset::Powder => (0.16, 0.002, 1.7),
        Preset::Sand => (0.38, 0.002, 1.3),
        Preset::Soil => (0.6, 0.006, 0.95),
    };
    let launch = (factor * impact.speed_m_s).min(6.);
    // dv/dt = g + (wind − v) / τ を初速から積分。短い時刻の桁落ちを避ける。
    let flight = move |tau: f32| {
        let terminal = Vec3::from(impact.wind_m_s) - Vec3::Y * (gravity_m_s2 * tau);
        let travel = -tau * (-age / tau).exp_m1();
        (terminal, travel)
    };
    let common = flight(tau);
    let mut rng = Rng::new(impact.seed);
    (0..count).filter_map(move |slot| {
        let [x, y] = rng.circle();
        let radial = u * x + v * y;
        let (radius, spread, vertical, lateral, (terminal, travel)) = if impact.preset == Preset::Powder {
            // 小粒を多く、投射角は鉛直付近も含める。小粒ほど早く周囲の風に追従する。
            let r = rng.unit();
            let scale = 0.28 + 1.15 * r * r;
            let spread = rng.range(0., 0.2);
            (size * scale, spread, rng.range(0.2, 1.35), rng.range(0., 1.15), flight(tau * scale))
        } else {
            (size * rng.range(0.35, 1.45), rng.range(0., 0.25), rng.range(0.45, 1.2), rng.range(0.35, 1.1), common)
        };
        let source = origin + radial * (impact.radius_m * spread) + n * radius;
        let initial = (n * vertical + radial * lateral) * launch;
        let delta = initial * travel + terminal * (age - travel);
        (age == 0. || delta.dot(n) > 0.).then(|| (slot, Mat4::from_translation(source + delta) * Mat4::from_scale(Vec3::splat(radius))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mesh;

    fn strike() -> Impact {
        Impact {
            time_s: 1.,
            point_m: [0.; 3],
            normal: [-0.6, 0.8, 0.],
            speed_m_s: 1.,
            depth_m: 0.03,
            radius_m: 0.2,
            seed: 123,
            wind_m_s: [0.; 3],
            particles: 32,
            preset: Preset::Snow,
        }
    }

    // Integrity: INV-025
    #[test]
    fn launch_numbers_survive_earlier_grains_landing() {
        let event = Impact { preset: Preset::Powder, particles: 96, ..strike() };
        let initial: Vec<_> = launched(&event, 1., 9.81).collect();
        let mid: Vec<_> = launched(&event, 1.15, 9.81).collect();
        assert_eq!(initial.len(), 96);
        assert!(mid.windows(2).any(|w| w[0].0 + 1 < w[1].0));
        for &(slot, matrix) in &mid {
            assert_eq!(initial[slot as usize].1.x_axis, matrix.x_axis);
        }
        assert_eq!(mid, launched(&event, 1.15, 9.81).collect::<Vec<_>>());
        assert_eq!(launched(&event, 3., 9.81).count(), 0);
    }

    // Integrity: INV-025
    #[test]
    fn slope_marks_are_local_bounded_and_seekable() {
        let hit = strike();
        let later = Impact { time_s: 2., depth_m: 0.02, ..hit };
        let mut original = grain(hit.preset);
        // 面上の中心、内壁、縁、半径の外の順。実際の地形の分割境界も同一頂点を共有する。
        let edge = [0.04, 0.03, 0.];
        let points = vec![hit.point_m, edge, [0., 0., 0.165], [0.4, 0.3, 0.]];
        original.parts[0].mesh =
            Mesh { positions: points.clone(), normals: vec![hit.normal; 4], uvs: vec![[0.1, 0.3]; 4], ..Default::default() };
        original.parts.push(original.parts[0].clone());
        let sample = |t| {
            let mut frame = original.clone();
            let changed = deform(&mut frame, &[hit, later], t);
            (frame, changed)
        };
        let (late, changed) = sample(3.);
        assert!(changed);
        assert_eq!(sample(0.9), (original.clone(), false));
        assert_eq!(sample(1.), (late.clone(), true));
        assert_eq!(late.parts[0], late.parts[1]);
        let mesh = &late.parts[0].mesh;
        let normal = Vec3::from(hit.normal);
        assert!((Vec3::from(mesh.positions[0]).dot(normal) + hit.depth_m).abs() < 1e-6);
        assert!(mesh.positions[1][1] < edge[1]);
        assert!(mesh.positions[2][1] > 0.);
        assert_eq!(mesh.positions[3], points[3]);
        assert_eq!(mesh.normals[3], hit.normal);
        assert_eq!(mesh.uvs, original.parts[0].mesh.uvs);
        // 変形後の法線は、斜面に沿った断面の接線と直交する。
        let height = |d: f32| edge[1] + 0.75 * d + hit.mark(Vec3::from(edge) + Vec3::new(d, 0.75 * d, 0.)).unwrap().0;
        let tangent = Vec3::new(1., (height(0.0001) - height(-0.0001)) / 0.0002, 0.);
        assert!(Vec3::from(mesh.normals[1]).dot(tangent).abs() < 0.001);
    }

    // Integrity: INV-025
    #[test]
    fn seeded_grains_are_seekable_and_stop_at_the_plane() {
        let hit = strike();
        let g = 9.81;
        assert!(particles(&hit, 0., g).is_empty());
        assert!(particles(&Impact { speed_m_s: 0., ..hit }, 1., g).is_empty());
        assert_eq!(particles(&hit, 1., g).len(), 32);
        let early = particles(&hit, 1.04, g);
        assert_eq!(early.len(), 32);
        assert!(particles(&hit, 1.95, g).is_empty());
        assert_eq!(particles(&hit, 1.95, 0.1).len(), 32);
        assert_eq!(early, particles(&hit, 1.04, g));
        assert_ne!(early, particles(&Impact { seed: 124, ..hit }, 1.04, g));
        let windy = particles(&Impact { wind_m_s: [0., 0., 2.], ..hit }, 1.04, g);
        assert_eq!(windy.len(), 32);
        for (m, w) in early.iter().zip(&windy) {
            let center = m.w_axis.truncate();
            let radius = m.x_axis.x;
            assert!(center.dot(Vec3::from(hit.normal)) >= radius);
            assert!(w.w_axis.z > center.z);
        }
        let rising = Impact { wind_m_s: [0., 30., 0.], ..hit };
        assert_eq!(particles(&rising, 2.99, g).len(), 32);
        assert!(particles(&rising, 3., g).is_empty());
    }

    #[test]
    fn powder_has_a_core_and_finer_grains_at_the_same_seed() {
        let snow = Impact { normal: [0., 1., 0.], particles: 112, seed: 914, ..strike() };
        let powder = Impact { preset: Preset::Powder, ..snow };
        let sample = |hit: &Impact| particles(hit, 1.04, 9.81);
        let (a, b) = (sample(&snow), sample(&powder));
        assert_eq!(b, sample(&powder));
        assert_eq!(a.len(), b.len());
        let radius = |m: &Mat4| m.x_axis.x;
        assert!(b.iter().zip(&a).all(|(p, s)| radius(p) < radius(s)));
        let core = |m: &&Mat4| m.w_axis.x.hypot(m.w_axis.z) < 0.02;
        assert_eq!(a.iter().filter(core).count(), 0);
        assert!(b.iter().filter(core).count() >= 5);
        assert_eq!(snow.mark(Vec3::ZERO), powder.mark(Vec3::ZERO));
    }

    #[test]
    fn invalid_impact_parameters_are_refused() {
        let hit = strike();
        hit.check().unwrap();
        for invalid in [
            Impact { normal: [0., -1., 0.], ..hit },
            Impact { normal: [0., 1.01, 0.], ..hit },
            Impact { normal: [f32::NAN, 1., 0.], ..hit },
            Impact { wind_m_s: [0., 0., f32::INFINITY], ..hit },
            Impact { radius_m: 0., ..hit },
            Impact { depth_m: -0.01, ..hit },
            Impact { particles: 129, ..hit },
        ] {
            assert!(invalid.check().is_err());
        }
    }
}
