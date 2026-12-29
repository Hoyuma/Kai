//! 指定平面の上下 1 mm を接触とする。連続して触れた同一頂点だけを追う。
use crate::world::WorldState;
use crate::{
    Kai, KaiError, Result, Store, movie,
    service::{visible_nodes, world_matrices},
};
use glam::Vec3;
use serde::{Deserialize, Serialize};

pub(super) const EPS: f32 = 0.001;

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
    #[serde(default)]
    pub slope_x: f32,
    #[serde(default)]
    pub slope_z: f32,
    #[serde(default)]
    pub trace: bool,
}

#[derive(Serialize, Debug)]
pub struct ContactSample {
    pub time_s: f32,
    pub gap_m: f32,
    pub drift_m: Option<f32>,
    pub point_m: [f32; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface_gap_y_m: Option<f32>,
    #[serde(skip)]
    pub(crate) local: Vec3,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<Vec<ContactSample>>,
}

impl Contact {
    pub(crate) fn normal(&self) -> Vec3 {
        Vec3::new(-self.slope_x, 1., -self.slope_z).normalize()
    }
}

impl Kai {
    pub fn world_contact(&self, store: &Store, c: &Contact) -> Result<ContactReport> {
        let (at, s) = Self::shot_world(store, &c.world_id)?;
        if at.generation != c.base_generation {
            return Err(KaiError::conflict("世界が変わりました。再読込してから計測してください"));
        }
        self.measure_contact(store, &s, c)
    }

    pub(crate) fn measure_contact(&self, store: &Store, s: &WorldState, c: &Contact) -> Result<ContactReport> {
        s.check_conditions()?;
        let frames = movie::frame_count(c.start, c.end, c.fps)?;
        if !(-10000.0..=10000.0).contains(&c.plane_y_m) {
            return Err(KaiError::invalid("指定平面の高さは −10000〜10000 m です"));
        }
        if ![c.slope_x, c.slope_z].iter().all(|x| (-2.0..=2.0).contains(x)) {
            return Err(KaiError::invalid("傾きは各軸 −2〜2 です"));
        }
        if c.trace && frames > 600 {
            return Err(KaiError::new("limit_exceeded", "時系列とベイクは 600 コマまでです"));
        }
        let normal = c.normal();
        let n = s.nodes.iter().find(|n| n.id == c.node_id).ok_or_else(|| KaiError::not_found("計測する配置がありません"))?;
        if s.usage.get(&c.node_id).is_some_and(|u| u.role != crate::world::Role::Solid) {
            return Err(KaiError::invalid("遠景と風揺れ専用の配置は計測できません"));
        }
        if !visible_nodes(&s.nodes).contains(n.id.as_str()) {
            return Err(KaiError::invalid("計測する配置と親を表示してください"));
        }
        let id = n.revision.as_deref().ok_or_else(|| KaiError::invalid("モデルのある配置を選んでください"))?;
        let r = store.revision(id)?;
        if r.id != id || Some(&r.asset_id) != n.asset.as_ref() {
            return Err(KaiError::corrupt("計測するモデルと版が一致しません"));
        }
        // 表示のキャッシュがあっても、ベイクの入力は固定した版から再照合する。
        let model = store.load_model(&r)?;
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
            generation: c.base_generation,
            trace: c.trace.then(Vec::new),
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
        let mut anchors = vec![None::<Vec3>; points.len()];
        for i in 0..frames {
            let t = movie::time_of(c.start, c.fps, i);
            let pose = world_matrices(&s.nodes, Some(t))[n.id.as_str()];
            let mut lowest = (Vec3::ZERO, Vec3::ZERO);
            let mut gap = f32::INFINITY;
            let mut drift = None::<f32>;
            for (a, &p) in anchors.iter_mut().zip(&points) {
                let v = pose.transform_point3(p);
                if !v.is_finite() {
                    return Err(KaiError::invalid("頂点の座標が計測範囲を超えました"));
                }
                let h = normal.dot(v - Vec3::Y * c.plane_y_m);
                if !h.is_finite() {
                    return Err(KaiError::invalid("面からの距離が計測範囲を超えました"));
                }
                if h < gap {
                    gap = h;
                    lowest = (v, p);
                }
                if h.abs() > EPS {
                    *a = None;
                    continue;
                }
                if let Some(start) = *a {
                    let delta = v - start;
                    let d = (delta - normal * delta.dot(normal)).length();
                    if !d.is_finite() {
                        return Err(KaiError::invalid("移動量が計測範囲を超えました"));
                    }
                    drift = Some(d.max(drift.unwrap_or(0.)));
                } else {
                    *a = Some(v);
                }
            }
            if let Some(series) = &mut report.trace {
                let surface_gap_y_m = if !s.impacts.iter().any(|i| i.event.depth_m > 0.) {
                    None
                } else {
                    let marks: Vec<_> = s.impacts.iter().map(|i| &i.event).filter(|e| e.depth_m > 0. && e.time_s <= t).collect();
                    let p = lowest.0;
                    s.terrain.as_ref().and_then(|land| land.marked_height(p.x, p.z, &marks)).map(|y| p.y - y)
                };
                series.push(ContactSample {
                    surface_gap_y_m,
                    time_s: t,
                    gap_m: gap,
                    drift_m: if gap.abs() <= EPS { drift } else { None },
                    point_m: lowest.0.to_array(),
                    local: lowest.1,
                });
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
