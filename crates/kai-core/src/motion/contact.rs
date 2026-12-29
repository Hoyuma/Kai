//! 水平面の上下 1 mm を接触とする。連続して触れた同一頂点だけを追う。
use crate::{
    Kai, KaiError, Result, Store, movie,
    service::{visible_nodes, world_matrices},
};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

const EPS: f32 = 0.001;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    pub world_id: String,
    pub base_generation: u64,
    pub node_id: String,
    pub start: f32,
    pub end: f32,
    pub fps: u32,
    pub plane_y_m: f32,
}

#[derive(Serialize, Debug)]
pub struct ContactReport {
    pub generation: u64,
    pub revision_id: String,
    pub node_id: String,
    pub frames: u32,
    pub contact_frames: u32,
    pub penetrating_frames: u32,
    pub first_contact_s: Option<f32>,
    pub min_gap_m: f32,
    pub max_gap_m: f32,
    pub drift_m: Option<f32>,
    pub drift_at_s: Option<f32>,
}

impl Kai {
    pub fn world_contact(&self, store: &Store, c: &Contact) -> Result<ContactReport> {
        let frames = movie::frame_count(c.start, c.end, c.fps)?;
        if !(-10000.0..=10000.0).contains(&c.plane_y_m) {
            return Err(KaiError::invalid("水平面の高さは −10000〜10000 m です"));
        }
        let (at, s) = Self::shot_world(store, &c.world_id)?;
        if at.generation != c.base_generation {
            return Err(KaiError::conflict("世界が変わりました。再読込してから計測してください"));
        }
        let n = s.nodes.iter().find(|n| n.id == c.node_id).ok_or_else(|| KaiError::not_found("計測する配置がありません"))?;
        if !visible_nodes(&s.nodes).contains(n.id.as_str()) {
            return Err(KaiError::invalid("計測する配置と親を表示してください"));
        }
        let id = n.revision.as_deref().ok_or_else(|| KaiError::invalid("モデルのある配置を選んでください"))?;
        let r = store.revision(id)?;
        if r.id != id || Some(&r.asset_id) != n.asset.as_ref() {
            return Err(KaiError::corrupt("計測するモデルと版が一致しません"));
        }
        let model = self.model(store, &r)?;
        let vertices = model.parts.iter().map(|p| p.mesh.positions.len()).sum::<usize>();
        if vertices > 1_000_000 || vertices > 20_000_000 / frames as usize || s.nodes.len() > 2_000_000 / frames as usize {
            return Err(KaiError::new("limit_exceeded", "計測する区間を短くするか、100 万頂点以内の部位を選んでください"));
        }
        // GLB の未使用の POSITION は画面には出ない。同じ点を複数の面が共有しても 1 回だけ計測する。
        let mut points = Vec::with_capacity(vertices);
        for part in &model.parts {
            let mesh = &part.mesh;
            if !mesh.indices.len().is_multiple_of(3) {
                return Err(KaiError::corrupt("三角形の頂点番号が足りません"));
            }
            let mut used = vec![false; mesh.positions.len()];
            for &index in &mesh.indices {
                let i = index as usize;
                let seen = used.get_mut(i).ok_or_else(|| KaiError::corrupt("三角形の頂点番号が範囲外です"))?;
                if !*seen {
                    points.push(Vec3::from(mesh.positions[i]));
                    *seen = true;
                }
            }
        }
        if points.is_empty() {
            return Err(KaiError::invalid("計測する三角形がありません"));
        }
        let mut report = ContactReport {
            generation: at.generation,
            revision_id: r.id,
            node_id: c.node_id.clone(),
            frames,
            contact_frames: 0,
            penetrating_frames: 0,
            first_contact_s: None,
            min_gap_m: f32::INFINITY,
            max_gap_m: f32::NEG_INFINITY,
            drift_m: None,
            drift_at_s: None,
        };
        let mut anchors = vec![None::<Vec2>; points.len()];
        for i in 0..frames {
            let t = movie::time_of(c.start, c.fps, i);
            let pose = world_matrices(&s.nodes, Some(t))[n.id.as_str()];
            let mut gap = f32::INFINITY;
            let mut drift = None::<f32>;
            for (a, &p) in anchors.iter_mut().zip(&points) {
                let v = pose.transform_point3(p);
                if !v.is_finite() {
                    return Err(KaiError::invalid("頂点の座標が計測範囲を超えました"));
                }
                let h = v.y - c.plane_y_m;
                gap = gap.min(h);
                if h.abs() > EPS {
                    *a = None;
                    continue;
                }
                let xz = Vec2::new(v.x, v.z);
                if let Some(start) = *a {
                    let d = xz.distance(start);
                    if !d.is_finite() {
                        return Err(KaiError::invalid("移動量が計測範囲を超えました"));
                    }
                    drift = Some(d.max(drift.unwrap_or(0.)));
                } else {
                    *a = Some(xz);
                }
            }
            report.min_gap_m = report.min_gap_m.min(gap);
            report.max_gap_m = report.max_gap_m.max(gap);
            if gap < -EPS {
                report.penetrating_frames += 1;
                anchors.fill(None);
            } else if gap <= EPS {
                report.contact_frames += 1;
                report.first_contact_s.get_or_insert(t);
                if let Some(d) = drift
                    && report.drift_m.is_none_or(|max| d > max)
                {
                    report.drift_m = Some(d);
                    report.drift_at_s = Some(t);
                }
            }
        }
        Ok(report)
    }
}
