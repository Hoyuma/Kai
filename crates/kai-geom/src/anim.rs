use crate::Transform;
use glam::Vec4;
use serde::{Deserialize, Serialize};

/// キーから次のキーまでの進み方 (契約 §20)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    /// 一定の速さ
    #[default]
    Linear,
    /// 滑らかな出入り。前の区間も滑らかなら、このキーで止まらずに通る
    Smooth,
    /// このキーでいったん止まってから、滑らかに出る
    SmoothStop,
}

impl Ease {
    pub fn is_linear(&self) -> bool {
        *self == Self::Linear
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// 秒
    pub time: f32,
    pub transform: Transform,
    /// 一定の速さなら書かない。前の形式のまま読める
    #[serde(default, skip_serializing_if = "Ease::is_linear")]
    pub ease: Ease,
}

/// 補間する値。[位置, 回転, 拡大]
type Pose = [Vec4; 3];

fn pose(t: &Transform) -> Pose {
    let v = |a: [f32; 3]| Vec4::new(a[0], a[1], a[2], 0.0);
    [v(t.translation), Vec4::from(t.quat()), v(t.scale)]
}

/// 同じ向きを表す 2 つの四元数のうち、`near` に近い方。
fn toward(near: Vec4, q: Vec4) -> Vec4 {
    if near.dot(q) < 0.0 { -q } else { q }
}

/// 滑らかな区間の境目 `i` での速さ。端と、止まるキーと、止まっている区間と、一定の速さとの境目では 0。
fn speed(keys: &[Keyframe], i: usize, k: usize) -> Vec4 {
    if i == 0 || i + 1 >= keys.len() || keys[i - 1].ease == Ease::Linear || keys[i].ease != Ease::Smooth {
        return Vec4::ZERO;
    }
    let now = pose(&keys[i].transform)[k];
    let at = |j: usize| {
        let v = pose(&keys[j].transform)[k];
        if k == 1 { toward(now, v) } else { v }
    };
    let (before, after) = (now - at(i - 1), at(i + 1) - now);
    let [h, g] = [keys[i].time - keys[i - 1].time, keys[i + 1].time - keys[i].time].map(|t| t.max(1.0e-6));
    let v = (before + after) / (h + g);
    if k == 2 {
        // 拡大率は軸ごとに独立。間のキーの値の外 (0 や負) へ出ないよう、軸ごとに速さを抑える
        let (a, b) = (before / h, after / g);
        let most = 3.0 * a.abs().min(b.abs());
        return Vec4::select(a.cmpgt(Vec4::ZERO) ^ b.cmpgt(Vec4::ZERO), Vec4::ZERO, v.clamp(-most, most));
    }
    // 片方の区間がずっと遅いとき、行き過ぎて戻らないようにする
    v.clamp_length_max(3.0 * (before.length() / h).min(after.length() / g))
}

/// 位置と拡大は線形、回転は球面線形で補間する。滑らかな区間では、前後のキーから決めた速さでつなぐ。範囲外は端の値。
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
    let h = (b.time - a.time).max(1.0e-6);
    let f = (t - a.time) / h;
    let (from, to) = (pose(&a.transform), pose(&b.transform));
    let made: Pose = if a.ease == Ease::Linear {
        [from[0].lerp(to[0], f), a.transform.quat().slerp(b.transform.quat(), f).into(), from[2].lerp(to[2], f)]
    } else {
        let (f2, f3) = (f * f, f * f * f);
        std::array::from_fn(|k| {
            // 終わりの側の四元数は、始まりの側と符号をそろえる。速さも同じだけ裏返す
            let end = if k == 1 { toward(from[k], to[k]) } else { to[k] };
            let sign = if end == to[k] { 1.0 } else { -1.0 };
            from[k] * (2.0 * f3 - 3.0 * f2 + 1.0)
                + end * (3.0 * f2 - 2.0 * f3)
                + (speed(keys, next - 1, k) * (f3 - 2.0 * f2 + f) + speed(keys, next, k) * sign * (f3 - f2)) * h
        })
    };
    Some(Transform {
        translation: made[0].truncate().to_array(),
        rotation: made[1].normalize_or(to[1]).to_array(),
        scale: made[2].truncate().to_array(),
    })
}
