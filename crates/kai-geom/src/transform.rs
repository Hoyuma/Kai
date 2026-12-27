use crate::GeomError;
use glam::{EulerRot, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// `T · R · S`。回転は四元数 [x, y, z, w]。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self { translation: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3] }
    }
}

impl Transform {
    pub fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale.into(), self.quat(), self.translation.into())
    }

    pub fn quat(&self) -> Quat {
        let q = Quat::from_array(self.rotation);
        if q.is_finite() && q.length_squared() > 1e-12 { q.normalize() } else { Quat::IDENTITY }
    }

    pub fn euler_deg(&self) -> [f32; 3] {
        let (x, y, z) = self.quat().to_euler(EulerRot::XYZ);
        // -0.0 を 0.0 にそろえる
        [x, y, z].map(|v| v.to_degrees() + 0.0)
    }

    pub fn set_euler_deg(&mut self, d: [f32; 3]) {
        self.rotation = Quat::from_euler(EulerRot::XYZ, d[0].to_radians(), d[1].to_radians(), d[2].to_radians()).normalize().to_array();
    }

    pub fn check(&self) -> Result<(), GeomError> {
        let t = Vec3::from(self.translation);
        if !t.is_finite() || t.abs().max_element() > 1.0e6 {
            return Err(GeomError::new("invalid_argument", "位置は ±1,000,000 m 以内の有限値で指定してください"));
        }
        if !self.rotation.iter().all(|v| v.is_finite()) || Quat::from_array(self.rotation).length_squared() < 1e-6 {
            return Err(GeomError::new("invalid_argument", "回転が不正です"));
        }
        if !self.scale.iter().all(|v| v.is_finite() && (1.0e-6..=1.0e6).contains(&v.abs())) {
            return Err(GeomError::new("invalid_argument", "拡大率は 0 以外の有限値で指定してください"));
        }
        Ok(())
    }
}
