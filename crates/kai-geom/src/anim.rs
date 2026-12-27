use crate::Transform;
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// 秒
    pub time: f32,
    pub transform: Transform,
}

/// 位置と拡大は線形、回転は球面線形で補間する。範囲外は端の値。
pub fn sample(keys: &[Keyframe], t: f32) -> Option<Transform> {
    let first = keys.first()?;
    if t <= first.time {
        return Some(first.transform);
    }
    let next = keys.partition_point(|k| k.time <= t);
    if next >= keys.len() {
        return keys.last().map(|k| k.transform);
    }
    let (a, b) = (&keys[next - 1], &keys[next]);
    let f = (t - a.time) / (b.time - a.time).max(1.0e-6);
    let lerp = |x: [f32; 3], y: [f32; 3]| Vec3::from(x).lerp(y.into(), f).to_array();
    Some(Transform {
        translation: lerp(a.transform.translation, b.transform.translation),
        rotation: a.transform.quat().slerp(b.transform.quat(), f).to_array(),
        scale: lerp(a.transform.scale, b.transform.scale),
    })
}
