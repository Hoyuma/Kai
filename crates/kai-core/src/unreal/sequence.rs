//! 界の動画と同じ時刻で、1 カットのワールド姿勢を焼く (ADR 0044)。
use super::{Target, expected};
use crate::{KaiError, Result, movie, service::world_matrices, world::WorldState};
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    pub camera_id: String,
    pub start: f32,
    pub end: f32,
    pub fps: u32,
}

#[derive(Serialize)]
pub(super) struct Sequence {
    pub fps: u32,
    pub frames: u32,
    pub camera_label: String,
    pub tracks: Vec<Track>,
}

#[derive(Serialize)]
pub(super) struct Track {
    label: String,
    samples: Vec<[f32; 12]>,
}

pub(super) fn pose(m: Mat4, camera: bool) -> Result<[f32; 12]> {
    let axis = |p: Vec3| Vec3::new(-p.z, p.x, p.y);
    let [x, y, z] = [m.x_axis, m.y_axis, m.z_axis].map(|v| v.truncate());
    let [sx, sy, sz] = [x, y, z].map(|v| v.length());
    let [a, b, c] = [x, y, z].map(|v| v.normalize_or_zero());
    let [px, py, pz] = expected(m.w_axis.truncate().into());
    if ![sx, sy, sz].iter().all(|s| *s > 0. && *s <= 1e6)
        || ![px, py, pz].iter().all(|t| t.abs() <= 1e12)
        || !a.cross(b).abs_diff_eq(c, 1e-5)
        || [a.dot(b), b.dot(c), c.dot(a)].iter().any(|v| v.abs() > 1e-5)
    {
        return Err(KaiError::invalid("反転、せん断、極端な座標や倍率を含む姿勢は Sequencer に渡せません"));
    }
    let f = axis(if camera { -c } else { a });
    let up = axis(b);
    Ok([px, py, pz, f.x, f.y, f.z, up.x, up.y, up.z, sx, sz, sy])
}

impl Shot {
    pub(super) fn bake(&self, s: &WorldState, actors: &[Target]) -> Result<Sequence> {
        let frames = movie::frame_count(self.start, self.end, self.fps)?;
        let camera = s.camera(Some(&self.camera_id))?;
        let label = actors
            .iter()
            .find(|a| a.owner == self.camera_id && a.size_cm.is_none())
            .ok_or_else(|| KaiError::not_found("撮影用のカメラがありません"))?
            .label
            .clone();
        let nodes: HashMap<_, _> = s.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        let mut moving = Vec::new();
        for a in actors {
            let Some(mut n) = nodes.get(a.owner.as_str()).copied() else { continue };
            for _ in 0..=nodes.len() {
                if !n.keyframes.is_empty() {
                    moving.push(a);
                    break;
                }
                let Some(p) = &n.parent else { break };
                n = nodes.get(p.as_str()).copied().ok_or_else(|| KaiError::corrupt("親の配置がありません"))?;
            }
        }
        let count = moving.len() + 1;
        if frames > 3600 || count > 512 || count * frames as usize > 60000 {
            return Err(KaiError::new(
                "limit_exceeded",
                format!("Sequencer の上限は 3600 枚、512 トラック、合計 60000 姿勢です。指定は {frames} 枚、{count} トラックです"),
            ));
        }
        let track = |label: String| Track { label, samples: Vec::with_capacity(frames as usize) };
        let mut tracks = vec![track(label.clone())];
        tracks.extend(moving.iter().map(|a| track(a.label.clone())));
        let mut last = None;
        for i in 0..frames {
            let t = movie::time_of(self.start, self.fps, i);
            if last.is_some_and(|prev| t <= prev) {
                return Err(KaiError::invalid("フレームの時刻が重なります"));
            }
            last = Some(t);
            let mut cam = camera.pose(Some(t));
            cam.scale = [1.; 3];
            tracks[0].samples.push(pose(cam.matrix(), true)?);
            if moving.is_empty() {
                continue;
            }
            let matrices = world_matrices(&s.nodes, Some(t));
            for (a, track) in moving.iter().zip(&mut tracks[1..]) {
                let m = matrices.get(a.owner.as_str()).ok_or_else(|| KaiError::corrupt("動く配置が見つかりません"))?;
                track.samples.push(pose(*m, false).map_err(|e| KaiError::invalid(format!("{} の {i} 枚目: {}", a.label, e.message)))?);
            }
        }
        Ok(Sequence { fps: self.fps, frames, camera_label: label, tracks })
    }
}
