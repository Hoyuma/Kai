//! 撮影を始めずに画角とピントを比べる (ADR 0054)。
use super::{CineLens, ShotCamera, check_size, check_world_base};
use crate::{Kai, KaiError, Result, Store, model::HeadRef, movie};
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FocusRack {
    pub start: f32,
    pub end: f32,
    pub to_m: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShotPlan {
    pub world_id: String,
    pub base_generation: u64,
    pub camera_id: String,
    pub width: u32,
    pub height: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<f32>,
    pub lens: CineLens,
    pub target_m: [f32; 3],
    pub fps: u32,
    pub shutter_deg: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rack: Option<FocusRack>,
}

#[derive(Debug, Serialize)]
pub struct ShotEstimate {
    pub plan: ShotPlan,
    pub head: HeadRef,
    pub lens: CineLens,
    pub focal_length_mm: f32,
    pub sensor_height_mm: f32,
    pub sensor_width_mm: f64,
    pub vertical_fov_deg: f64,
    pub horizontal_fov_deg: f64,
    pub exposure_ev: f32,
    pub shutter_s: f64,
    pub depth_m: f32,
    pub target_px: Option<[f64; 2]>,
    pub in_frame: bool,
    pub suggested_focus_m: Option<f32>,
    pub blur_diameter_px: Option<f64>,
    pub dof_near_m: f64,
    pub dof_far_m: Option<f64>,
    pub limitations: &'static str,
}

impl ShotPlan {
    fn sample_lens(&self, camera: &ShotCamera) -> Result<CineLens> {
        self.lens.check()?;
        self.lens.check_focus(camera)?;
        let Some(r) = self.rack else { return Ok(self.lens) };
        let time = self.time.ok_or_else(|| KaiError::invalid("ピント送りには時刻が必要です"))?;
        if !(0.0..r.end).contains(&r.start) || !(0.0..=86400.0).contains(&r.end) {
            return Err(KaiError::invalid("ピント送りは 0〜86400 秒で、終点を始点より後にしてください"));
        }
        let end = CineLens { focus_distance_m: r.to_m, ..self.lens };
        end.check()?;
        end.check_focus(camera)?;
        if time <= r.start {
            return Ok(self.lens);
        }
        if time >= r.end {
            return Ok(end);
        }
        let t = (f64::from(time) - f64::from(r.start)) / (f64::from(r.end) - f64::from(r.start));
        let u = t * t * (3.0 - 2.0 * t);
        let power = (1.0 - u) / f64::from(self.lens.focus_distance_m) + u / f64::from(r.to_m);
        Ok(CineLens { focus_distance_m: power.recip() as f32, ..self.lens })
    }
}

impl Kai {
    pub fn plan_shot(&self, store: &Store, p: ShotPlan) -> Result<ShotEstimate> {
        check_size(p.width, p.height)?;
        if p.time.is_some_and(|t| !(0.0..=86400.0).contains(&t)) || !p.target_m.iter().all(|v| v.abs() <= 100_000.0) {
            return Err(KaiError::invalid("時刻または目標点が範囲外です"));
        }
        if !movie::FPS.contains(&p.fps) || !(1.0..=360.0).contains(&p.shutter_deg) {
            return Err(KaiError::invalid("24 / 30 / 60 fps、シャッター角 1〜360 度で指定してください"));
        }
        let (at, state) = Self::shot_world(store, &p.world_id)?;
        check_world_base(Some(p.base_generation), at.generation)?;
        let camera = state.camera(Some(&p.camera_id))?;
        let lens = p.sample_lens(camera)?;
        let view = camera.view(p.time, state.environment.exposure_ev);
        let local = view.pose.inverse().transform_point3(Vec3::from(p.target_m));
        if !local.is_finite() {
            return Err(KaiError::invalid("目標点をカメラから測れません"));
        }
        let depth_m = -local.z;
        let (w, h) = (f64::from(p.width), f64::from(p.height));
        let f = f64::from(camera.focal_length_mm);
        let sensor = f64::from(camera.sensor_height_mm);
        let sensor_width_mm = sensor * w / h;
        let f_px = f * h / sensor;
        let target_px = (depth_m > camera.near_m).then(|| {
            let scale = f_px / f64::from(depth_m);
            [w * 0.5 + scale * f64::from(local.x), h * 0.5 - scale * f64::from(local.y)]
        });
        let in_frame = target_px.is_some_and(|[x, y]| (0.0..w).contains(&x) && (0.0..h).contains(&y));
        let target_lens = CineLens { focus_distance_m: depth_m, ..lens };
        let can_focus = in_frame && target_lens.check().is_ok() && target_lens.check_focus(camera).is_ok();

        // 一定画角。開口直径 (m) × 焦点距離 (px) × 合焦面と目標点の逆深度差 (1/m)。
        let k = f / (1000.0 * f64::from(lens.f_stop)) * f_px;
        let power = f64::from(lens.focus_distance_m).recip();
        let far = power - k.recip();
        Ok(ShotEstimate {
            head: at.head,
            lens,
            focal_length_mm: camera.focal_length_mm,
            sensor_height_mm: camera.sensor_height_mm,
            sensor_width_mm,
            vertical_fov_deg: 2.0 * (sensor / (2.0 * f)).atan().to_degrees(),
            horizontal_fov_deg: 2.0 * (sensor_width_mm / (2.0 * f)).atan().to_degrees(),
            exposure_ev: view.exposure_ev,
            shutter_s: f64::from(p.shutter_deg) / 360.0 / f64::from(p.fps),
            depth_m,
            target_px,
            in_frame,
            suggested_focus_m: can_focus.then_some(depth_m),
            blur_diameter_px: target_px.map(|_| k * (power - f64::from(depth_m).recip()).abs()),
            dof_near_m: (power + k.recip()).recip(),
            dof_far_m: (far > 0.0).then(|| far.recip()),
            limitations: "画枠のみで遮蔽は未検査。ぼけは円形開口、被写界深度は直径1 pxで試算。シャッターは計画値で描画には未反映。",
            plan: p,
        })
    }
}
