//! 空の見え方 (ADR 0023)。空のたくさんの向きから影の地図を撮っておき、各点から空がどれだけ見えるかを数える。

use glam::{Mat4, Vec3};

/// 空の向きの数
pub(crate) const DIRS: usize = 48;
/// 範囲の段。それぞれの半径 (m)
pub(crate) const REACH: [f32; 3] = [12.0, 60.0, 400.0];
pub(crate) const SIDE: u32 = 512;
pub(crate) const MAPS: usize = DIRS * REACH.len();

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct OpenData {
    pub matrices: [[[f32; 4]; 4]; MAPS],
    /// 向きと、その向きの空の明るさ
    pub dirs: [[f32; 4]; DIRS],
    pub sky: [[f32; 4]; DIRS],
    pub center: [f32; 4],
    pub bounce: [f32; 4],
}

/// 上半分の空を、同じ広さずつに分ける向き (フィボナッチの並び)。
pub(crate) fn directions() -> [Vec3; DIRS] {
    std::array::from_fn(|i| {
        let y = (i as f32 + 0.5) / DIRS as f32;
        let a = i as f32 * 2.399_963_2;
        let r = (1.0 - y * y).sqrt();
        Vec3::new(r * a.cos(), y, r * a.sin())
    })
}

pub(crate) struct Open {
    pub all: wgpu::TextureView,
    pub layers: Vec<wgpu::TextureView>,
    pub matrices: Vec<Mat4>,
    pub made: u64,
}

impl Open {
    pub fn new(d: &wgpu::Device) -> Self {
        let t = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("open"),
            size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: MAPS as u32 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let layer = |k| {
            t.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: k,
                array_layer_count: Some(1),
                ..Default::default()
            })
        };
        Self {
            all: t.create_view(&Default::default()),
            layers: (0..MAPS as u32).map(layer).collect(),
            matrices: vec![Mat4::IDENTITY; MAPS],
            made: 0,
        }
    }
}
