//! 一定姿勢の物体を世界条件で動かし、通常のキーと初回衝突の記録に変換する (ADR 0051)。
use super::{BakeContact, BakedImpact, Contact};
use crate::{
    Kai, KaiError, Result, Store,
    world::{Weather, WorldState, check_keys},
};
use glam::Vec3;
use kai_geom::{
    Ease, Keyframe, Transform,
    ballistic::{HZ, Motion},
    impact::{Impact, Preset},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Body {
    pub node_id: String,
    pub seconds: f32,
    pub velocity_m_s: [f32; 3],
    pub mass_kg: f32,
    pub drag_kg_s: f32,
    pub friction: f32,
    pub restitution: f32,
    pub particles: u32,
    pub seed: u32,
    pub preset: Preset,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyRecord {
    pub input: Body,
    pub revision_id: String,
    pub initial: Transform,
    pub support_m: [f32; 3],
    pub normal: [f32; 3],
    pub half_width_m: f32,
    pub weather: Weather,
    pub first_hit_s: Option<f32>,
    pub impulse_ns: f32,
}

impl Body {
    pub(crate) fn apply(&self, kai: &Kai, store: &Store, s: &mut WorldState) -> Result<()> {
        if self.particles > 128 {
            return Err(KaiError::invalid("飛散は 0〜128 粒です"));
        }
        let n = s.nodes.iter().find(|n| n.id == self.node_id).ok_or_else(|| KaiError::not_found("計算する配置がありません"))?;
        if n.parent.is_some() || !n.keyframes.is_empty() || s.nodes.iter().any(|child| child.parent.as_ref() == Some(&self.node_id)) {
            return Err(KaiError::invalid("親子関係と既存のキーがない配置を選んでください"));
        }
        let initial = n.transform;
        let normal = s.ground_normal()?;
        // 姿勢が固定なので、支持点は一度だけ測ればよい。未使用頂点の除外も world_contact と共通。
        let c = Contact {
            world_id: String::new(),
            base_generation: 0,
            node_id: self.node_id.clone(),
            start: 0.,
            end: 1. / 30.,
            fps: 30,
            plane_y_m: 0.,
            slope_x: -normal.x / normal.y,
            slope_z: -normal.z / normal.y,
            trace: true,
        };
        let report = kai.measure_contact(store, s, &c)?;
        let point = report.trace.as_ref().and_then(|t| t.first()).ok_or_else(|| KaiError::invalid("支持点がありません"))?.point_m;
        let motion = Motion {
            seconds: self.seconds,
            velocity_m_s: self.velocity_m_s.into(),
            mass_kg: self.mass_kg,
            drag_kg_s: self.drag_kg_s,
            friction: self.friction,
            restitution: self.restitution,
            wind_m_s: s.weather.wind_m_s.into(),
            gravity_m_s2: s.weather.gravity_m_s2,
        };
        let half_width_m = s.terrain.as_ref().map_or(0., |t| t.size_m * 0.5);
        let path = motion.solve(point.into(), normal, half_width_m)?;
        let mut keys: Vec<_> = path
            .offsets
            .into_iter()
            .map(|(time, offset)| Keyframe {
                time,
                transform: Transform { translation: (Vec3::from(initial.translation) + offset).into(), ..initial },
                ease: Ease::Linear,
            })
            .collect();
        check_keys(&mut keys)?;
        let record = BodyRecord {
            input: self.clone(),
            revision_id: report.revision_id.clone(),
            initial,
            support_m: point,
            normal: normal.into(),
            half_width_m,
            weather: s.weather,
            first_hit_s: path.first_hit.as_ref().map(|hit| hit.time_s),
            impulse_ns: path.first_hit.as_ref().map_or(0., |hit| hit.impulse_ns),
        };
        if let Some(hit) = path.first_hit
            && self.particles > 0
        {
            let input = BakeContact {
                node_id: self.node_id.clone(),
                start: 0.,
                end: keys.last().expect("初期キー").time,
                fps: HZ,
                plane_y_m: 0.,
                slope_x: c.slope_x,
                slope_z: c.slope_z,
                pin: false,
                preset: self.preset,
                radius_m: 0.1,
                depth_m: 0.,
                particles: self.particles,
                seed: self.seed,
                wind_m_s: [0.; 3],
            };
            let event = Impact {
                time_s: hit.time_s,
                point_m: hit.point_m.into(),
                normal: normal.into(),
                speed_m_s: hit.speed_m_s.min(100.),
                depth_m: input.depth_m,
                radius_m: input.radius_m,
                seed: input.seed,
                wind_m_s: input.wind_m_s,
                particles: input.particles,
                preset: input.preset,
            };
            s.impacts.push(BakedImpact { input, revision_id: report.revision_id, event });
        }
        s.node(&self.node_id)?.keyframes = keys;
        s.bodies.insert(self.node_id.clone(), record);
        Ok(())
    }
}
