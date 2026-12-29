//! 固定した GLB の回転列を部位のローカルキーに焼く。ADR 0047。
use super::{combine, node, summary};
use crate::{
    Kai, KaiError, Result, Store,
    model::{FileRole, SceneState},
    world::WorldState,
};
use kai_geom::{Ease, Keyframe, Transform, clips::RotationClip};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Read;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transfer {
    pub revision_id: String,
    pub node_id: String,
    pub animation: usize,
    pub source_node: usize,
    #[serde(default)]
    pub start: f32,
    pub seconds: f32,
    #[serde(default = "once")]
    pub repeats: u32,
    #[serde(default)]
    pub axis_deg: [f32; 3],
    #[serde(default)]
    pub overlay: bool,
}
fn once() -> u32 {
    1
}

pub struct Library {
    pub revision_id: String,
    pub asset_id: String,
    pub note: String,
    pub tracks: Vec<RotationClip>,
}

fn closed(keys: &[Keyframe]) -> bool {
    let a = keys[0].transform.quat();
    let b = keys[keys.len() - 1].transform.quat();
    (a - b).length().min((a + b).length()) <= 0.001_f32.to_radians() * 0.5
}

impl Kai {
    pub(crate) fn clip_source(&self, store: &Store, scene: &SceneState, revision: &str) -> Result<Library> {
        const MAX: u64 = 128 * 1024 * 1024;
        let rev = store.revision(revision)?;
        if rev.id != revision {
            return Err(KaiError::corrupt("指定した版と一致しません"));
        }
        crate::service::find_asset(scene, &rev.asset_id)?;
        let f = rev.file(FileRole::Display).ok_or_else(|| KaiError::invalid("表示用 GLB を持つ版を選んでください"))?;
        if f.bytes > MAX {
            return Err(KaiError::new("limit_exceeded", "動きの取り込みは 128 MiB までです"));
        }
        let file = std::fs::File::open(store.revision_file(&rev, FileRole::Display)?)?;
        let mut bytes = Vec::new();
        file.take(MAX + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != f.bytes || crate::store::sha256(&bytes) != f.sha256 {
            return Err(KaiError::corrupt("GLB が読み込み中に変わりました"));
        }
        let tracks = kai_geom::clips::read(&bytes)?;
        Ok(Library { revision_id: revision.into(), asset_id: rev.asset_id, tracks, note: rev.note })
    }

    pub fn clip_library(&self, store: &Store, revision: &str) -> Result<Library> {
        let snap = store.load()?;
        if !snap.warnings.is_empty() {
            return Err(KaiError::corrupt("復旧した作品です。内容を確認してください"));
        }
        self.clip_source(store, &snap.state, revision)
    }
}

impl Library {
    pub fn catalog(&self) -> Value {
        let tracks: Vec<_> = self
            .tracks
            .iter()
            .map(|c| {
                let k = &c.keys;
                json!({"animation":c.animation,"source_node":c.node,"name":c.name,"target":c.target,
                "keys":k.len(),"seconds":k[k.len()-1].time-k[0].time,"rotation_closed":closed(k)})
            })
            .collect();
        json!({"asset_id":self.asset_id,"revision_id":self.revision_id,"note":self.note,"license":null,"tracks":tracks,
        "limits":"ローカル回転のみ。位置、拡大、スキン、モーフは移しません。動作と権利の確認が必要です"})
    }

    pub fn keys(&self, s: &WorldState, t: &Transfer) -> Result<Vec<Keyframe>> {
        let n = node(s, &t.node_id)?;
        if !t.overlay && !n.keyframes.is_empty() {
            return Err(KaiError::invalid("既存のキーに重ねる場合は overlay を指定してください"));
        }
        if self.revision_id != t.revision_id {
            return Err(KaiError::invalid("クリップの版が異なります"));
        }
        let source = self
            .tracks
            .iter()
            .find(|c| c.animation == t.animation && c.node == t.source_node)
            .ok_or_else(|| KaiError::not_found("この版に指定された回転列がありません"))?;
        let k = &source.keys;
        let start = t.start;
        let end = start + t.seconds;
        if !(0.1..=3600.).contains(&t.seconds)
            || !(0.0..=86400.).contains(&start)
            || end > 86400.
            || !(1..=120).contains(&t.repeats)
            || !t.axis_deg.iter().all(|a| (-360.0..=360.0).contains(a))
        {
            return Err(KaiError::invalid("開始、長さ、回数または軸の指定が範囲外です"));
        }
        let first = k[0].transform.quat();
        if !k.iter().skip(1).any(|key| {
            let b = key.transform.quat();
            (first - b).length_squared().min((first + b).length_squared()) > 1e-12
        }) {
            return Err(KaiError::invalid("回転が変わる列を選んでください"));
        }
        if t.repeats > 1 && !closed(k) {
            return Err(KaiError::invalid("開始と終了の向きが違うため繰り返せません"));
        }
        // 半回転の近くでは端点を閉じたときの僅かな丸めで slerp の向きが反転する。
        let mut samples = Vec::with_capacity(k.len());
        for pair in k.windows(2) {
            let a = pair[0].transform.quat();
            let b = pair[1].transform.quat();
            samples.push((pair[0].time, a));
            if a.dot(b).abs() < 0.001 {
                samples.push((pair[0].time.midpoint(pair[1].time), a.slerp(b, 0.5)));
            }
        }
        let final_key = k[k.len() - 1];
        samples.push((final_key.time, final_key.transform.quat()));
        let count = (samples.len() - 1) * t.repeats as usize + 1;
        if count > 10000 {
            return Err(KaiError::new("limit_exceeded", "反復後は 1 万キーまでです"));
        }
        let mut basis = Transform::default();
        basis.set_euler_deg(t.axis_deg);
        let axis = basis.quat();
        let span = k[k.len() - 1].time - k[0].time;
        let mut delta = Vec::with_capacity(count);
        for cycle in 0..t.repeats {
            for (j, &(at, q)) in samples.iter().enumerate() {
                let last = j + 1 == samples.len();
                if last && cycle + 1 < t.repeats {
                    continue;
                }
                let phase = (cycle as f32 + (at - k[0].time) / span) / t.repeats as f32;
                let time = if last { end } else { start + phase * t.seconds };
                let mut transform = Transform::default();
                if j != 0 && !(last && t.repeats > 1) {
                    transform.rotation = (axis * (first.inverse() * q) * axis.inverse()).normalize().to_array();
                }
                delta.push(Keyframe { time, transform, ease: Ease::Linear });
            }
        }
        if delta.windows(2).any(|w| w[1].time - w[0].time < 1e-6) {
            return Err(KaiError::invalid("キーの時間間隔が短すぎます"));
        }
        combine(n, &delta)
    }

    pub fn preview(&self, s: &WorldState, t: &Transfer) -> Result<Value> {
        let keys = self.keys(s, t)?;
        Ok(summary(node(s, &t.node_id)?, &keys, t.start, t.seconds))
    }
}
