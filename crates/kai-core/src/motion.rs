//! 部位ごとの動きを試算し、既存の編集可能なローカルキーへ変換する。
mod bake;
mod body;
mod contact;
mod library;
pub use bake::{BakeContact, BakedImpact};
pub use body::{Body, BodyRecord};
pub use contact::{Contact, ContactReport, ContactSample};
pub use library::{Library, Transfer};

use crate::{KaiError, Result, model::Node, world::WorldState};
use glam::{Quat, Vec3};
use kai_geom::{Ease, Keyframe, sample};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Clip {
    Flap,
    Sweep,
    Sway,
    Reuse,
}

impl Clip {
    pub const ALL: [Self; 4] = [Self::Flap, Self::Sweep, Self::Sway, Self::Reuse];
    pub fn name(self) -> &'static str {
        match self {
            Self::Flap => "羽ばたき",
            Self::Sweep => "尾振り",
            Self::Sway => "風揺れ",
            Self::Reuse => "別の部位から回転を移す",
        }
    }
    pub fn default_degrees(self) -> f32 {
        match self {
            Self::Flap => 32.,
            Self::Sweep => 18.,
            Self::Sway => 5.,
            Self::Reuse => 0.,
        }
    }
    pub fn axis(self) -> &'static str {
        match self {
            Self::Flap | Self::Sway => "Z",
            Self::Sweep => "Y",
            Self::Reuse => "元と同じ",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    pub node_id: String,
    pub clip: Clip,
    #[serde(default)]
    pub start: f32,
    pub seconds: f32,
    pub cycles: Option<u32>,
    pub degrees: Option<f32>,
    pub source_id: Option<String>,
    #[serde(default)]
    pub overlay: bool,
}

fn node<'a>(state: &'a WorldState, id: &str) -> Result<&'a Node> {
    state.nodes.iter().find(|n| n.id == id).ok_or_else(|| KaiError::not_found(format!("配置 {id} がありません")))
}

/// 符号が逆でも同じ向きを表す四元数は同じ回転として扱う。
pub fn reusable(n: &Node) -> bool {
    let Some(first) = n.keyframes.first() else { return false };
    let a = first.transform.quat();
    n.keyframes.iter().skip(1).any(|k| {
        let b = k.transform.quat();
        (a - b).length_squared().min((a + b).length_squared()) > 1e-12
    })
}

impl Motion {
    fn deltas(&self, state: &WorldState) -> Result<Vec<Keyframe>> {
        let Self { start, seconds, .. } = *self;
        if !(0.1..=3600.).contains(&seconds) || !(0.0..=86400.).contains(&start) || start + seconds > 86400. {
            return Err(KaiError::invalid("開始は 0 秒以上、長さは 0.1〜3600 秒、終了は 86400 秒以内です"));
        }
        let mut curve = Vec::new();
        let mut add = |phase: f32, q: Quat, ease: Ease| {
            let mut k = Keyframe { time: start + seconds * phase, transform: Default::default(), ease };
            k.transform.rotation = q.normalize().to_array();
            curve.push(k);
        };
        if self.clip == Clip::Reuse {
            let id = self.source_id.as_deref().ok_or_else(|| KaiError::invalid("転用元を選んでください"))?;
            if id == self.node_id || self.degrees.is_some() || self.cycles.is_some() {
                return Err(KaiError::invalid("転用には別の配置を指定し、角度と回数は省いてください"));
            }
            let source = node(state, id)?;
            if !reusable(source) {
                return Err(KaiError::invalid("回転が変わる部位を選んでください"));
            }
            let keys = &source.keyframes;
            let first = keys[0];
            let span = keys[keys.len() - 1].time - first.time;
            for k in keys {
                add((k.time - first.time) / span, first.transform.quat().inverse() * k.transform.quat(), k.ease);
            }
        } else {
            let cycles = self.cycles.unwrap_or(1);
            let angle = self.degrees.unwrap_or_else(|| self.clip.default_degrees());
            if self.source_id.is_some() || !(1..=120).contains(&cycles) || !(-120.0..=120.0).contains(&angle) || angle == 0. {
                return Err(KaiError::invalid("回数は 1〜120、角度は ±120° 以内で 0 以外、転用元は省いてください"));
            }
            let (axis, points): (Vec3, &[(f32, f32)]) = match self.clip {
                Clip::Flap => (Vec3::Z, &[(0., 0.), (0.29, 1.), (0.46, 0.26), (0.62, -0.84), (0.83, -0.48)]),
                Clip::Sweep => (Vec3::Y, &[(0., 0.), (0.25, 1.), (0.5, 0.), (0.75, -1.)]),
                Clip::Sway => (Vec3::Z, &[(0., 0.), (0.16, 0.34), (0.32, 0.24), (0.51, 1.), (0.76, -0.22), (0.88, 0.09)]),
                Clip::Reuse => unreachable!(),
            };
            for i in 0..cycles {
                for &(u, v) in points {
                    add((i as f32 + u) / cycles as f32, Quat::from_axis_angle(axis, (angle * v).to_radians()), Ease::Smooth);
                }
            }
            add(1., Quat::IDENTITY, Ease::SmoothStop);
        }
        if curve.iter().any(|k| !k.time.is_finite()) || curve.windows(2).any(|pair| pair[1].time - pair[0].time < 1e-6) {
            return Err(KaiError::invalid("時間の精度が足りません。秒数を伸ばすか回数を減らしてください"));
        }
        Ok(curve)
    }

    pub fn keys(&self, state: &WorldState) -> Result<Vec<Keyframe>> {
        let n = node(state, &self.node_id)?;
        if !n.keyframes.is_empty() && !self.overlay {
            return Err(KaiError::invalid("既に動きがあります。重ねる場合は overlay を指定してください"));
        }
        combine(n, &self.deltas(state)?)
    }
}
fn combine(n: &Node, delta: &[Keyframe]) -> Result<Vec<Keyframe>> {
    let start = delta[0].time;
    let end = delta[delta.len() - 1].time;
    let mut out = n.keyframes.clone();
    for d in delta {
        if n.keyframes.binary_search_by(|k| (k.time + 0.).total_cmp(&(d.time + 0.))).is_err() {
            out.push(Keyframe { time: d.time, transform: sample(&n.keyframes, d.time).unwrap_or(n.transform), ease: d.ease });
        }
    }
    if out.len() > 10000 {
        return Err(KaiError::new("limit_exceeded", "合計 10000 キーを超えます"));
    }
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    for k in &mut out {
        if k.time >= start && k.time <= end {
            let q = sample(delta, k.time).ok_or_else(|| KaiError::invalid("動きにキーがありません"))?.quat();
            if q != Quat::IDENTITY {
                k.transform.rotation = (k.transform.quat() * q).normalize().to_array();
            }
            k.transform.check()?;
        }
    }
    Ok(out)
}

impl Motion {
    pub fn preview(&self, state: &WorldState) -> Result<Value> {
        let n = node(state, &self.node_id)?;
        let keys = self.keys(state)?;
        Ok(summary(n, &keys, self.start, self.seconds))
    }
}
fn summary(n: &Node, keys: &[Keyframe], start: f32, seconds: f32) -> Value {
    let within = keys.iter().filter(|k| k.time >= start && k.time <= start + seconds);
    let preview:Vec<_>=within.map(|k|json!({"time":k.time,"rotation_deg":k.transform.euler_deg(),"location":k.transform.translation,"scale":k.transform.scale,"ease":k.ease})).collect();
    json!({"node_id":n.id,"revision_id":n.revision,"before":n.keyframes.len(),"after":keys.len(),"keys":preview})
}

pub fn catalog(state: &WorldState) -> Value {
    let clips: Vec<_> = Clip::ALL
        .iter()
        .filter(|c| **c != Clip::Reuse)
        .map(|c| json!({"clip":c,"name":c.name(),"axis":c.axis(),"degrees":c.default_degrees(),"loop":true,"source":"Kai"}))
        .collect();
    let sources:Vec<_>=state.nodes.iter().filter(|n|reusable(n)).map(|n|{
        let a=n.keyframes[0];let b=n.keyframes[n.keyframes.len()-1];
        json!({"node_id":n.id,"revision_id":n.revision,"name":n.name,"seconds":b.time-a.time,"keys":n.keyframes.len(),"rotation_closed":a.transform.quat().dot(b.transform.quat()).abs()>0.999999,"license":null})
    }).collect();
    json!({"clips":clips,"sources":sources,"limits":"部位の原点を軸にしたローカル回転のみ。転用元の権利と軸の一致、関節限界・接地・衝突は未判定"})
}
