//! 姿勢を固定した物体の並進。基準面は原点を通る。回転と物体同士の衝突は扱わない (ADR 0051)。
use crate::GeomError;
use glam::{DVec3, Vec3};

pub const HZ: u32 = 240;
const STEP: f64 = 1. / HZ as f64;

#[derive(Clone, Copy)]
pub struct Motion {
    pub seconds: f32,
    pub velocity_m_s: Vec3,
    pub mass_kg: f32,
    pub drag_kg_s: f32,
    pub friction: f32,
    pub restitution: f32,
    pub wind_m_s: Vec3,
    pub gravity_m_s2: f32,
}

#[derive(Debug, PartialEq)]
pub struct Hit {
    pub time_s: f32,
    pub point_m: Vec3,
    pub speed_m_s: f32,
    pub impulse_ns: f32,
}

#[derive(Debug, PartialEq)]
pub struct Path {
    /// 時刻（秒）と初期配置からの変位（m）。
    pub offsets: Vec<(f32, Vec3)>,
    pub first_hit: Option<Hit>,
}

struct Solver {
    n: DVec3,
    k: f64,
    force_per_kg: DVec3,
    friction: f64,
}

fn brake(v: DVec3, loss: f64) -> DVec3 {
    let speed = v.length();
    if speed <= loss { DVec3::ZERO } else { v * (1. - loss / speed) }
}

impl Solver {
    /// 一定の重力と風の下で dv/dt = force_per_kg − k v を積分した変位と終了速度。
    fn flight(&self, v: DVec3, dt: f64) -> (DVec3, DVec3) {
        let a = self.force_per_kg - self.k * v;
        let (t, area) = self.integrals(dt);
        (v * dt + a * area, v + a * t)
    }

    fn integrals(&self, dt: f64) -> (f64, f64) {
        if self.k * dt < 1e-8 {
            (dt, dt * dt * 0.5)
        } else {
            let t = -(-self.k * dt).exp_m1() / self.k;
            (t, (dt - t) / self.k)
        }
    }

    fn tangent(&self, v: DVec3) -> DVec3 {
        v - self.n * self.n.dot(v)
    }

    /// 必要な法線力積に比例して面内速度を減らす。静止摩擦の範囲ならその場に留まる。
    fn slide(&self, v: DVec3, dt: f64) -> (DVec3, DVec3) {
        if dt <= 0. {
            return (DVec3::ZERO, v);
        }
        let (t, area) = self.integrals(dt);
        let trial = v + (self.force_per_kg - self.k * v) * t;
        let next = brake(self.tangent(trial), self.friction * (-trial.dot(self.n)).max(0.));
        // 接線の摩擦力を刻みの中で一定と近似。抵抗が強くても台形則で過走しないよう、
        // 終速度を生む加速度で変位も積分する。
        (v * dt + (next - v) * (area / t), next)
    }

    /// 風で上昇に転じる場合、両端が地上でも区間内の最低点まで調べる。
    fn crossing(&self, gap: f64, v: DVec3) -> Option<f64> {
        let vn = self.n.dot(v);
        if gap <= 0. && vn < 0. {
            return Some(0.);
        }
        let (delta, end) = self.flight(v, STEP);
        let mut hi = STEP;
        if end.dot(self.n) > 0. {
            if vn >= 0. {
                return None;
            }
            let a = self.force_per_kg.dot(self.n);
            hi = if self.k == 0. { -vn / a } else { (-self.k * vn / a).ln_1p() / self.k };
            if gap + self.flight(v, hi).0.dot(self.n) > 0. {
                return None;
            }
        } else if gap + delta.dot(self.n) > 0. {
            return None;
        }
        let mut lo = 0.;
        for _ in 0..32 {
            let mid = (lo + hi) * 0.5;
            if gap + self.flight(v, mid).0.dot(self.n) > 0. { lo = mid } else { hi = mid }
        }
        Some(hi)
    }
}

impl Motion {
    /// 支持点の開始位置は三角形で使用される頂点のうち平面に最も近い点。
    pub fn solve(&self, support: Vec3, normal: Vec3, half_width_m: f32) -> Result<Path, GeomError> {
        if !(0.1..=10.).contains(&self.seconds)
            || !(0.01..=10000.).contains(&self.mass_kg)
            || !(0.0..=100.).contains(&self.drag_kg_s)
            || !(0.0..=2.).contains(&self.friction)
            || !(0.0..=1.).contains(&self.restitution)
            || !(0.1..=30.).contains(&self.gravity_m_s2)
            || !self.velocity_m_s.is_finite()
            || self.velocity_m_s.abs().max_element() > 100.
            || !self.wind_m_s.is_finite()
            || self.wind_m_s.abs().max_element() > 30.
            || !normal.is_finite()
            || (normal.length() - 1.).abs() > 1e-5
            || normal.y < 0.3
            || !support.is_finite()
            || !(5.0..=10000.).contains(&half_width_m)
        {
            return Err(GeomError::new("invalid_argument", "物体の初速、質量、抵抗、摩擦、反発、時間、世界条件を確認してください"));
        }
        let n = normal.as_dvec3().normalize();
        let k = f64::from(self.drag_kg_s) / f64::from(self.mass_kg);
        let solver = Solver {
            n,
            k,
            friction: self.friction.into(),
            force_per_kg: self.wind_m_s.as_dvec3() * k - DVec3::Y * f64::from(self.gravity_m_s2),
        };
        let start = support.as_dvec3();
        let gap = start.dot(n);
        if gap < -f64::from(0.001_f32) {
            return Err(GeomError::new("invalid_argument", "物体が地形にめり込んでいます。面まで持ち上げてください"));
        }
        let mut p = start - n * gap.min(0.);
        let mut v = self.velocity_m_s.as_dvec3();
        let mut sliding = gap <= 0. && v.dot(n).abs() < 1e-10 && solver.force_per_kg.dot(n) <= 0.;
        let mut first_hit = None;
        let mut offsets = Vec::new();
        let mut record = |time: f32, at: DVec3| -> Result<(), GeomError> {
            if at.x.abs().max(at.z.abs()) > f64::from(half_width_m) {
                return Err(GeomError::new("invalid_argument", "支持点が地形の外に出ます。時間を短くするか地形を広げてください"));
            }
            offsets.push((time, (at - start).as_vec3()));
            Ok(())
        };
        record(0., p)?;
        for i in 0..(self.seconds * HZ as f32).round() as u32 {
            let mut remaining = STEP;
            if !sliding && let Some(dt) = solver.crossing(p.dot(n).max(0.), v) {
                let (delta, incoming) = solver.flight(v, dt);
                p = solver.tangent(p + delta);
                let speed = (-incoming.dot(n)).max(0.);
                let mut bounce = speed * f64::from(self.restitution);
                // 跳ねてから 1 刻み以内に再び地面に戻るなら、微小反発を止める。
                sliding = solver.flight(n * bounce, STEP).0.dot(n) <= 0.;
                if sliding {
                    bounce = 0.;
                }
                let impulse_per_kg = speed + bounce;
                v = brake(solver.tangent(incoming), solver.friction * impulse_per_kg) + n * bounce;
                let time = (f64::from(i) * STEP + dt) as f32;
                if first_hit.is_none() && speed > 0. {
                    first_hit = Some(Hit {
                        time_s: time,
                        point_m: p.as_vec3(),
                        speed_m_s: speed as f32,
                        impulse_ns: (impulse_per_kg * f64::from(self.mass_kg)) as f32,
                    });
                }
                if time > i as f32 / HZ as f32 && time < (i + 1) as f32 / HZ as f32 {
                    record(time, p)?;
                }
                remaining -= dt;
            }
            let (delta, next) = if sliding { solver.slide(v, remaining) } else { solver.flight(v, remaining) };
            p += delta;
            if sliding {
                p = solver.tangent(p);
            }
            v = next;
            record((i + 1) as f32 / HZ as f32, p)?;
        }
        Ok(Path { offsets, first_hit })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strong_drag_has_the_same_horizontal_travel_on_a_frictionless_plane() {
        let m = Motion { velocity_m_s: Vec3::X * 100., seconds: 0.1, friction: 0., mass_kg: 0.01, drag_kg_s: 100., ..drop_test() };
        for support in [Vec3::ZERO, Vec3::Y] {
            let path = m.solve(support, Vec3::Y, 5.).unwrap();
            assert!((path.offsets.last().unwrap().1.x - 0.01).abs() < 1e-6);
        }
    }

    fn drop_test() -> Motion {
        Motion {
            seconds: 1.,
            velocity_m_s: Vec3::ZERO,
            mass_kg: 2.,
            drag_kg_s: 0.,
            friction: 0.5,
            restitution: 0.5,
            wind_m_s: Vec3::ZERO,
            gravity_m_s2: 10.,
        }
    }

    // Integrity: INV-025
    #[test]
    fn a_bounce_has_an_exact_contact_key_and_normal_impulse() {
        let m = drop_test();
        let path = m.solve(Vec3::Y, Vec3::Y, 10.).unwrap();
        assert_eq!(path, m.solve(Vec3::Y, Vec3::Y, 10.).unwrap());
        let hit = path.first_hit.unwrap();
        assert!((hit.time_s - (2.0_f32 / 10.).sqrt()).abs() < 1e-6);
        assert!((hit.speed_m_s - 20.0_f32.sqrt()).abs() < 1e-5);
        assert!((hit.impulse_ns - 3. * hit.speed_m_s).abs() < 1e-5);
        assert!(path.offsets.contains(&(hit.time_s, -Vec3::Y)));
        assert!(path.offsets.windows(2).all(|p| p[0].0 < p[1].0));
        assert!(path.offsets.iter().all(|(_, d)| d.y >= -1.));
        let apex = path.offsets.iter().filter(|(t, _)| *t > hit.time_s).map(|(_, d)| d.y + 1.).fold(0., f32::max);
        assert!((apex - 0.25).abs() < 0.0001);
    }

    #[test]
    fn gravity_on_a_slope_must_overcome_friction_before_sliding() {
        let n = Vec3::new(-0.25, 1., 0.).normalize();
        let mut m = drop_test();
        let locked = m.solve(Vec3::ZERO, n, 5.).unwrap();
        assert!(locked.first_hit.is_none());
        assert!(locked.offsets.iter().all(|(_, d)| *d == Vec3::ZERO));
        m.friction = 0.;
        let slide = m.solve(Vec3::ZERO, n, 5.).unwrap();
        let d = slide.offsets.last().unwrap().1;
        assert!(d.dot(n).abs() < 1e-6);
        assert!(d.x < -1.);
        m.seconds = 10.;
        assert!(m.solve(Vec3::ZERO, n, 5.).is_err());
        assert!(m.solve(-n * 0.002, n, 5.).is_err());
    }

    #[test]
    fn a_strong_updraft_does_not_hide_a_collision_between_steps() {
        let m = Motion { velocity_m_s: Vec3::NEG_Y * 100., mass_kg: 0.01, drag_kg_s: 100., wind_m_s: Vec3::Y * 30., ..drop_test() };
        let support = Vec3::Y * 0.002;
        let path = m.solve(support, Vec3::Y, 5.).unwrap();
        let hit = path.first_hit.unwrap();
        assert!(hit.time_s > 0. && hit.time_s < STEP as f32);
        assert!(path.offsets.last().unwrap().1.y > 20.);
        assert!(path.offsets.iter().all(|(_, d)| d.y >= -support.y));
        let heavy = Motion { mass_kg: 1000., ..m }.solve(support, Vec3::Y, 5.).unwrap();
        assert!(heavy.first_hit.unwrap().speed_m_s > hit.speed_m_s);
    }
}
