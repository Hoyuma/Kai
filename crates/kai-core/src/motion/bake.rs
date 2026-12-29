//! 同じ世代の計測から、編集可能な位置キーと世界座標の接触イベントを作る。
use super::Contact;
use crate::{
    Kai, KaiError, Result, Store,
    service::world_matrix,
    world::{WorldState, check_keys},
};
use glam::{Mat4, Vec3};
use kai_geom::{
    Ease, Keyframe,
    impact::{Impact, Preset},
    sample,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BakeContact {
    pub node_id: String,
    pub start: f32,
    pub end: f32,
    pub fps: u32,
    pub plane_y_m: f32,
    #[serde(default)]
    pub slope_x: f32,
    #[serde(default)]
    pub slope_z: f32,
    pub pin: bool,
    pub preset: Preset,
    pub radius_m: f32,
    pub depth_m: f32,
    pub particles: u32,
    pub seed: u32,
    #[serde(default)]
    pub wind_m_s: [f32; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BakedImpact {
    pub input: BakeContact,
    pub revision_id: String,
    pub event: Impact,
}

impl BakeContact {
    pub(crate) fn apply(&self, kai: &Kai, store: &Store, s: &mut WorldState) -> Result<()> {
        let c = Contact {
            world_id: String::new(),
            base_generation: 0,
            node_id: self.node_id.clone(),
            start: self.start,
            end: self.end,
            fps: self.fps,
            plane_y_m: self.plane_y_m,
            slope_x: self.slope_x,
            slope_z: self.slope_z,
            trace: true,
        };
        let report = kai.measure_contact(store, s, &c)?;
        let node = s.nodes.iter().find(|n| n.id == self.node_id).ok_or_else(|| KaiError::not_found("配置がありません"))?;
        let normal = c.normal();
        let mut event = Impact {
            point_m: [0.; 3],
            normal: normal.into(),
            time_s: self.start,
            speed_m_s: 0.,
            depth_m: self.depth_m,
            radius_m: self.radius_m,
            particles: self.particles,
            seed: self.seed,
            wind_m_s: self.wind_m_s,
            preset: self.preset,
        };
        event.check()?;
        let effects = self.depth_m > 0. || self.particles > 0;
        if !effects && !self.pin {
            return Err(KaiError::invalid("拘束、変形、粒子のいずれかを選んでください"));
        }
        if effects && (self.plane_y_m != 0. || !s.ground_normal()?.abs_diff_eq(normal, 1e-6)) {
            return Err(KaiError::invalid("接触面を地形と一致させてください"));
        }
        let mut keys: Vec<_> = node.keyframes.iter().copied().filter(|k| k.time < self.start || k.time >= self.end).collect();
        let mut anchor = None::<(Vec3, Vec3)>;
        let mut last = None::<(f32, Vec3)>;
        let mut events = Vec::new();
        let trace = report.trace.ok_or_else(|| KaiError::invalid("計測がありません"))?;
        for (i, f) in trace.iter().enumerate() {
            let t = f.time_s;
            if t >= self.end || (i > 0 && t <= trace[i - 1].time_s) {
                return Err(KaiError::invalid("時刻の精度が不足しています"));
            }
            let parent = node.parent.as_deref().map_or(Mat4::IDENTITY, |id| world_matrix(&s.nodes, id, Some(t)));
            let mut transform = sample(&node.keyframes, t).unwrap_or(node.transform);
            let shift = if f.gap_m <= super::contact::EPS {
                let (local, target) = if let Some(a) = anchor {
                    a
                } else {
                    let target = Vec3::from(f.point_m) - normal * f.gap_m;
                    if effects {
                        if events.len() + s.impacts.len() >= 32 {
                            return Err(KaiError::new("limit_exceeded", "接触の跡は 32 件までです"));
                        }
                        event.point_m = target.into();
                        event.time_s = t;
                        event.check()?;
                        if self.depth_m > 0.
                            && let Some(land) = &s.terrain
                        {
                            let before = land.marked_height(target.x, target.z, &[]);
                            let after = land.marked_height(target.x, target.z, &[&event]);
                            if !matches!((before,after),(Some(y),Some(h)) if h<y) {
                                return Err(KaiError::invalid("跡が地形に収まりません。位置、半径、地形の格子を確認してください"));
                            }
                        }
                        event.speed_m_s = if i == 0 {
                            0.
                        } else {
                            let prev = &trace[i - 1];
                            let before = world_matrix(&s.nodes, &node.id, Some(prev.time_s)).transform_point3(f.local);
                            ((before - Vec3::from(f.point_m)).dot(normal) / (t - prev.time_s)).clamp(0., 100.)
                        };
                        event.seed = self.seed.wrapping_add(events.len() as u32);
                        events.push(BakedImpact { input: self.clone(), revision_id: report.revision_id.clone(), event });
                    }
                    anchor = Some((f.local, target));
                    (f.local, target)
                };
                let delta = target - (parent * transform.matrix()).transform_point3(local);
                let tangent = delta - normal * delta.dot(normal);
                let correction = tangent - normal * f.gap_m - Vec3::Y * (self.depth_m / normal.y);
                last = Some((t, tangent));
                correction
            } else {
                anchor = None;
                last.map_or(Vec3::ZERO, |(at, offset)| offset * (1. - (t - at) / 0.15).max(0.))
            };
            if self.pin {
                if !parent.determinant().is_finite() || parent.determinant() == 0. {
                    return Err(KaiError::invalid("親の逆変換を計算できません"));
                }
                transform.translation = (Vec3::from(transform.translation) + parent.inverse().transform_vector3(shift)).into();
                keys.push(Keyframe { time: t, transform, ease: Ease::Linear });
            }
        }
        if last.is_none() {
            return Err(KaiError::invalid("範囲内に接触がありません"));
        }
        if self.pin {
            // 最初のキーより前は同じ姿勢で保持される。押し込みを接触前へ持ち越さない。
            if self.start > 0. {
                let before = (self.start - 1. / self.fps as f32).max(0.);
                if !keys.iter().any(|k| k.time >= before && k.time < self.start) {
                    keys.push(Keyframe {
                        time: before,
                        transform: sample(&node.keyframes, before).unwrap_or(node.transform),
                        ease: Ease::Linear,
                    });
                }
            }
            if !keys.iter().any(|k| k.time == self.end) {
                keys.push(Keyframe {
                    time: self.end,
                    transform: sample(&node.keyframes, self.end).unwrap_or(node.transform),
                    ease: Ease::Linear,
                });
            }
            check_keys(&mut keys)?;
            s.node(&self.node_id)?.keyframes = keys;
        }
        s.impacts.extend(events);
        Ok(())
    }
}
