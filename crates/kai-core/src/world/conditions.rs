//! 世界座標の効果をカメラ・再生順と独立に評価する (ADR 0049, 0050)。
use super::{Batch, Frame, WorldState, key};
use crate::{KaiError, Result};
use glam::{Mat4, Vec3};
use kai_geom::{
    impact::{self, Preset},
    noise::Rng,
    terrain::Relief,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Weather {
    pub wind_m_s: [f32; 3],
    pub gravity_m_s2: f32,
    pub temperature_c: f32,
    pub snowfall: u32,
    pub seed: u32,
}
impl Default for Weather {
    fn default() -> Self {
        Self { wind_m_s: [0.; 3], gravity_m_s2: 9.81, temperature_c: 0., snowfall: 0, seed: 0 }
    }
}
impl Weather {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub(super) fn check(&self) -> Result<()> {
        if self.snowfall > 256
            || !self.wind_m_s.iter().all(|x| (-30.0..=30.).contains(x))
            || !(0.1..=30.).contains(&self.gravity_m_s2)
            || !(-100.0..=100.).contains(&self.temperature_c)
        {
            return Err(KaiError::invalid("風・重力・気温・降雪量を確認してください"));
        }
        Ok(())
    }
    /// 4 m 角の試写域に入る粒。周期境界の前後も発生番号を保つ。境界をまたいで補間しない。
    pub fn snowfall_at(&self, t: f32, ground: Vec3) -> impl Iterator<Item = (u32, Mat4)> {
        let mut rng = Rng::new(self.seed);
        (0..self.snowfall.min(256)).filter_map(move |slot| {
            let offset = Vec3::new(rng.range(-2., 2.), rng.range(0., 4.), rng.range(-2., 2.));
            let fall = rng.range(0.65, 1.25) * (self.gravity_m_s2 / 9.81).sqrt();
            let v = Vec3::from(self.wind_m_s) - Vec3::Y * fall;
            let p = offset + v * t;
            let at = Vec3::new((p.x + 2.).rem_euclid(4.) - 2., p.y.rem_euclid(4.), (p.z + 2.).rem_euclid(4.) - 2.);
            let size = rng.range(0.001, 0.004);
            (at.dot(ground) > 0.).then(|| (slot, Mat4::from_translation(at) * Mat4::from_scale(Vec3::splat(size))))
        })
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    Solid,
    Backdrop,
    Foliage,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Usage {
    pub role: Role,
    pub partial: bool,
    pub baked_light: bool,
}

impl WorldState {
    pub fn ground_normal(&self) -> Result<Vec3> {
        if self.roads.is_empty() {
            match self.terrain.as_ref().map(|t| &t.relief) {
                Some(Relief::Flat) => return Ok(Vec3::Y),
                Some(Relief::Slope { grade_percent, direction_deg }) => {
                    let a = direction_deg.to_radians();
                    let k = -grade_percent * 0.01;
                    return Ok(Vec3::new(k * a.sin(), 1., k * a.cos()).normalize());
                }
                _ => {}
            }
        }
        Err(KaiError::invalid("跡と飛散には道路のない平地または一定斜面を使ってください"))
    }
    /// 格子に焼いた形と指定した中心の深さの差。複数の跡の重なりは個々の跡と分けて扱う。
    pub fn mark_warning(&self) -> Option<String> {
        let land = self.terrain.as_ref()?;
        let error = self
            .impacts
            .iter()
            .map(|b| &b.event)
            .filter(|e| e.depth_m > 0.)
            .filter_map(|e| {
                let [x, y, z] = e.point_m;
                let height = land.marked_height(x, z, &[e])?;
                Some((height - (y - e.depth_m / e.normal[1])).abs())
            })
            .max_by(f32::total_cmp)?;
        (error > 0.001).then(|| {
            format!("跡の中心で格子と指定深さが鉛直に最大 {:.2} mm ずれます。地形の分割数か跡の半径を増やしてください", error * 1000.)
        })
    }
    pub(crate) fn has_conditions(&self) -> bool {
        !self.bodies.is_empty() || !self.weather.is_default() || !self.usage.is_empty() || !self.impacts.is_empty()
    }
    pub(crate) fn has_dynamic_effects(&self) -> bool {
        !self.impacts.is_empty() || self.has_weather_motion()
    }
    pub(super) fn has_weather_motion(&self) -> bool {
        self.weather.snowfall > 0 || self.usage.values().any(|u| u.role == Role::Foliage) && self.weather.wind_m_s != [0.; 3]
    }
    pub(crate) fn check_conditions(&self) -> Result<()> {
        self.weather.check()?;
        if !self.usage.is_empty() {
            let parents: std::collections::HashSet<_> = self.nodes.iter().filter_map(|n| n.parent.as_deref()).collect();
            for n in &self.nodes {
                if self.usage.get(&n.id).is_some_and(|u| u.role == Role::Foliage) && (n.parent.is_some() || parents.contains(n.id.as_str()))
                {
                    return Err(KaiError::invalid("風で揺らす配置は親と子を外してください"));
                }
            }
        }
        if self.impacts.is_empty() {
            return Ok(());
        }
        let normal = self.ground_normal()?;
        let half = self.terrain.as_ref().map_or(0., |t| t.size_m / 2.);
        let mut count = 0;
        if self.impacts.len() > 32 {
            return Err(KaiError::new("limit_exceeded", "跡は32件までです"));
        }
        for b in &self.impacts {
            let e = &b.event;
            e.check()?;
            count += e.particles;
            let p = Vec3::from(e.point_m);
            if !normal.abs_diff_eq(e.normal.into(), 1e-6) || normal.dot(p).abs() > 0.001 || p.x.abs().max(p.z.abs()) > half {
                return Err(KaiError::invalid("跡の中心が地形の面にありません"));
            }
        }
        if count > 512 {
            return Err(KaiError::new("limit_exceeded", "飛散は合計512粒までです"));
        }
        Ok(())
    }
}

impl Frame {
    /// 原形から作ったフレームに一度だけ適用。Studio と撮影が共用。
    pub fn apply_conditions(&mut self, s: &WorldState, t: f32) {
        if !s.has_dynamic_effects() {
            return;
        }
        let w = s.weather;
        let wind = Vec3::from(w.wind_m_s);
        let axis = Vec3::Y.cross(wind);
        if let Some(unit) = axis.try_normalize() {
            for b in &mut self.batches {
                for (id, m) in b.owners.iter().zip(&mut b.worlds) {
                    if s.usage.get(id).is_some_and(|u| u.role == Role::Foliage) {
                        let pos = m.w_axis.truncate();
                        let phase = pos.dot(wind.normalize()) * 1.4 - t * 3.4;
                        let angle = (axis.length() * 0.025).min(0.32) * (0.72 + 0.28 * phase.sin());
                        *m = Mat4::from_translation(pos) * Mat4::from_axis_angle(unit, angle) * Mat4::from_translation(-pos) * *m;
                    }
                }
            }
        }
        let active: Vec<_> = s.impacts.iter().filter(|b| b.event.time_s <= t).map(|b| b.event).collect();
        let marks: Vec<_> = active.iter().copied().filter(|e| e.depth_m > 0.).collect();
        if !marks.is_empty()
            && let Some(b) = self.batches.iter_mut().find(|b| b.key.starts_with("land:"))
        {
            // 同じ凹みを毎コマ再計算しない。大きな地形を保持するのは直近の1件だけ。
            type Surface = Option<(String, Arc<kai_geom::Model>)>;
            static LAST: std::sync::Mutex<Surface> = std::sync::Mutex::new(None);
            let id = key("marked", &(&b.key, &marks));
            let found = LAST.lock().unwrap().as_ref().filter(|(k, _)| k == &id).map(|(_, m)| m.clone());
            if let Some(m) = found {
                b.model = m;
            } else {
                let mut m = (*b.model).clone();
                impact::deform(&mut m, &marks, t);
                b.model = Arc::new(m);
                *LAST.lock().unwrap() = Some((id.clone(), b.model.clone()));
            }
            b.key = id;
        }
        for preset in [Preset::Snow, Preset::Powder, Preset::Sand, Preset::Soil] {
            let mut worlds = if preset == Preset::Snow && w.snowfall > 0 {
                w.snowfall_at(t, s.ground_normal().unwrap_or(Vec3::Y)).map(|(_, m)| m).collect()
            } else {
                vec![]
            };
            for mut e in active.iter().copied().filter(|e| e.preset == preset) {
                e.wind_m_s = (wind + Vec3::from(e.wind_m_s)).into();
                worlds.extend(impact::launched(&e, t, w.gravity_m_s2).map(|(_, m)| m));
            }
            if !worlds.is_empty() {
                self.instances += worlds.len();
                self.batches.push(Batch {
                    key: key("grain", &preset),
                    name: format!("粒 {preset:?}"),
                    model: Arc::new(impact::grain(preset)),
                    owners: vec!["@grain".into(); worlds.len()],
                    worlds,
                    materials: vec![],
                    far: None,
                });
            }
        }
        self.id = Self::next_id();
    }
}
