use glam::{Mat4, Vec3, Vec4Swizzles};
use kai_core::geom::Bounds;

/// 注視点のまわりを回るカメラ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub fov: f32,
    pub ortho: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 0.5, 0.0),
            yaw: 35f32.to_radians(),
            pitch: 25f32.to_radians(),
            distance: 8.0,
            fov: 40f32.to_radians(),
            ortho: false,
        }
    }
}

impl Camera {
    /// 注視点から目へ向かう向き。
    pub fn back(&self) -> Vec3 {
        Vec3::new(self.yaw.sin() * self.pitch.cos(), self.pitch.sin(), self.yaw.cos() * self.pitch.cos())
    }
    pub fn eye(&self) -> Vec3 {
        self.target + self.back() * self.distance
    }
    pub fn right(&self) -> Vec3 {
        Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin())
    }
    pub fn up(&self) -> Vec3 {
        self.back().cross(self.right())
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.55, 1.55);
    }
    /// 画面の高さに対する移動量。
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let h = 2.0 * self.distance * (self.fov * 0.5).tan();
        self.target += (self.up() * dy - self.right() * dx) * h;
    }
    pub fn zoom(&mut self, amount: f32) {
        self.distance = (self.distance * (-amount).exp()).clamp(1.0e-3, 1.0e6);
    }
    pub fn fit(&mut self, b: &Bounds, aspect: f32) {
        self.target = b.center();
        let half = (self.fov * 0.5).tan() * aspect.min(1.0);
        self.distance = (b.radius().max(1.0e-3) * 1.08 / half.atan().sin()).clamp(1.0e-3, 1.0e6);
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        // 真上・真下でも上方向が決まるように、カメラ自身の軸で組み立てる
        let (r, u, b, e) = (self.right(), self.up(), self.back(), self.eye());
        let view = Mat4::from_cols(
            Vec3::new(r.x, u.x, b.x).extend(0.0),
            Vec3::new(r.y, u.y, b.y).extend(0.0),
            Vec3::new(r.z, u.z, b.z).extend(0.0),
            Vec3::new(-r.dot(e), -u.dot(e), -b.dot(e)).extend(1.0),
        );
        let (near, far) = (self.distance * 0.01, self.distance * 200.0);
        let p = if self.ortho {
            let h = self.distance * (self.fov * 0.5).tan();
            let (w, n, f) = (h * aspect, -far, far);
            Mat4::from_cols_array(&[
                1.0 / w,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0 / h,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0 / (n - f),
                0.0,
                0.0,
                0.0,
                n / (n - f),
                1.0,
            ])
        } else {
            let f = 1.0 / (self.fov * 0.5).tan();
            Mat4::from_cols_array(&[
                f / aspect,
                0.0,
                0.0,
                0.0,
                0.0,
                f,
                0.0,
                0.0,
                0.0,
                0.0,
                far / (near - far),
                -1.0,
                0.0,
                0.0,
                near * far / (near - far),
                0.0,
            ])
        };
        p * view
    }

    /// 画面上の位置 (-1〜1、Y は上) を通る光線。
    pub fn ray(&self, ndc: [f32; 2], aspect: f32) -> (Vec3, Vec3) {
        let h = (self.fov * 0.5).tan();
        let (x, y) = (ndc[0] * h * aspect, ndc[1] * h);
        if self.ortho {
            let o = self.target + (self.right() * x + self.up() * y) * self.distance + self.back() * self.distance * 200.0;
            (o, -self.back())
        } else {
            (self.eye(), (self.right() * x + self.up() * y - self.back()).normalize())
        }
    }

    pub fn project(&self, p: Vec3, aspect: f32) -> Option<[f32; 2]> {
        let c = self.view_proj(aspect) * p.extend(1.0);
        (c.w > 0.0).then(|| (c.xy() / c.w).to_array())
    }
}
