//! 空の見え方 (ADR 0023)。空のたくさんの向きから影の地図を撮っておき、各点から空がどれだけ見えるかを数える。

use glam::Vec3;

/// 空の向きの数
pub(crate) const DIRS: usize = 32;
/// 範囲の段。それぞれの半径 (m)
pub(crate) const REACH: [f32; 3] = [12.0, 60.0, 400.0];
pub(crate) const SIDE: u32 = 512;
/// 地面を撮る範囲の半径 (m)
pub(crate) const GROUND: [f32; 2] = [60.0, 400.0];
pub(crate) const GROUND_LEVELS: u32 = 8;
pub(crate) const MAPS: usize = DIRS * REACH.len();

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct OpenData {
    pub matrices: [[[f32; 4]; 4]; MAPS],
    /// 向きと、その向きの空の明るさ
    pub dirs: [[f32; 4]; DIRS],
    pub sky: [[f32; 4]; DIRS],
    pub center: [f32; 4],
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
    /// 真上から撮った、照らされた地面。[段][縮小]
    pub ground: Vec<Vec<wgpu::TextureView>>,
    pub ground_all: wgpu::TextureView,
    /// 地面の法線と、中心からの深さ
    pub place: Vec<wgpu::TextureView>,
    pub place_all: wgpu::TextureView,
    pub hdr: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    pub flat_depth: wgpu::TextureView,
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
        let stack = |levels| {
            d.create_texture(&wgpu::TextureDescriptor {
                label: Some("ground"),
                size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: GROUND.len() as u32 },
                mip_level_count: levels,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::world::HDR,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let one = |t: &wgpu::Texture, layer, level| {
            t.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let (g, p) = (stack(GROUND_LEVELS), stack(1));
        let ground: Vec<Vec<_>> = (0..GROUND.len() as u32).map(|k| (0..GROUND_LEVELS).map(|l| one(&g, k, l)).collect()).collect();
        let place = (0..GROUND.len() as u32).map(|k| one(&p, k, 0)).collect();
        let (ground_all, place_all) = (g.create_view(&Default::default()), p.create_view(&Default::default()));
        let flat = |f, n: u32| {
            let f = if n == 0 { crate::world::HDR } else { f };
            crate::texture(d, [SIDE; 2], f, if n == 0 { 4 } else { n }, wgpu::TextureUsages::RENDER_ATTACHMENT, &[])
                .create_view(&Default::default())
        };
        Self {
            all: t.create_view(&Default::default()),
            layers: (0..MAPS as u32).map(layer).collect(),
            ground,
            ground_all,
            place,
            place_all,
            hdr: flat(crate::DEPTH, 0),
            depth: flat(crate::DEPTH, 4),
            flat_depth: flat(crate::DEPTH, 1),
        }
    }
}
