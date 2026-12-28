//! 置いた場所ごとの環境の写し (ADR 0022)。物の中心から周りを 6 面に撮り、粗さごとにぼかして、反射に使う。

use crate::texture;
use glam::Vec3;

/// 同時に持つ写しの数
pub(crate) const SLOTS: usize = 8;
/// 粗さの段の数。空の反射 (`kai-geom` の `lighting(6)`) とそろえる
const LEVELS: u32 = 6;
/// 画面での半径がこの画素数より小さい物には使わない
const SMALL: f32 = 12.0;
/// これより大きい物は、1 か所の写しでは合わないので使わない (半径 m)
pub(crate) const LARGE: f32 = 25.0;

/// 立方体の面の (前, 上)。WebGPU の面の順
pub(crate) const FACES: [(Vec3, Vec3); 6] = [
    (Vec3::X, Vec3::Y),
    (Vec3::NEG_X, Vec3::Y),
    (Vec3::Y, Vec3::NEG_Z),
    (Vec3::NEG_Y, Vec3::Z),
    (Vec3::Z, Vec3::Y),
    (Vec3::NEG_Z, Vec3::Y),
];

/// 写し 1 つ。`who` が同じ物なら、撮り直すまで前の写しを使う。
#[derive(Clone, Default)]
pub(crate) struct Slot {
    pub who: String,
    /// 撮ったときの中身 (配置・材質・描けた形・光・空・霞・影の細かさ) の印。0 はまだ撮っていない
    pub made: u64,
    pub center: Vec3,
    /// 最後に使った描画と、撮った描画
    pub used: u64,
    pub at: u64,
}

/// 映り込みを持てる物。
pub(crate) struct Candidate {
    pub who: String,
    pub instance: u32,
    pub center: Vec3,
    /// いま視野に入っているか
    pub seen: bool,
    /// 画面の中心に置いたときの半径 (画素)。向きによらない
    pub pixels: f32,
}

/// 大きく見えるものから選ぶ。選ばれるかどうかの境目では、割合が 0 になるので、急に変わらない。
pub(crate) fn choose(mut all: Vec<Candidate>) -> Vec<(Candidate, f32)> {
    all.sort_by(|a, b| b.pixels.total_cmp(&a.pixels).then(a.instance.cmp(&b.instance)));
    let cut = all.get(SLOTS).map_or(SMALL, |c| c.pixels.max(SMALL));
    all.truncate(SLOTS);
    all.into_iter()
        .map(|c| {
            let k = ((c.pixels / cut - 1.0) / 0.3).clamp(0.0, 1.0);
            (c, k)
        })
        .filter(|c| c.1 > 0.0)
        .collect()
}

pub(crate) struct Near {
    pub side: u32,
    /// 全部の写し
    pub all: wgpu::TextureView,
    /// [写し × 6 + 面][段]
    faces: Vec<Vec<wgpu::TextureView>>,
    pub hdr: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    pub color: wgpu::TextureView,
    pub place: wgpu::TextureView,
    pub place_depth: wgpu::TextureView,
    raw: Vec<Vec<wgpu::TextureView>>,
    take: wgpu::BindGroup,
    halves: Vec<wgpu::BindGroup>,
    blur: wgpu::BindGroup,
    stride: u32,
    pub slots: Vec<Slot>,
    pub bytes: u64,
}

pub(crate) struct Tools {
    take_layout: wgpu::BindGroupLayout,
    cube_layout: wgpu::BindGroupLayout,
    pub take: wgpu::RenderPipeline,
    pub half: wgpu::RenderPipeline,
    pub blur: wgpu::RenderPipeline,
    pub none: wgpu::TextureView,
}

fn cube(d: &wgpu::Device, side: u32, count: u32, levels: u32) -> wgpu::Texture {
    d.create_texture(&wgpu::TextureDescriptor {
        label: Some("near"),
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: count * 6 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: crate::world::HDR,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}
fn cube_view(t: &wgpu::Texture, dimension: wgpu::TextureViewDimension, level: Option<u32>) -> wgpu::TextureView {
    t.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(dimension),
        base_mip_level: level.unwrap_or(0),
        mip_level_count: level.map(|_| 1),
        ..Default::default()
    })
}
fn face_views(t: &wgpu::Texture, layers: u32, levels: u32) -> Vec<Vec<wgpu::TextureView>> {
    let one = |layer, level| {
        t.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2),
            base_array_layer: layer,
            array_layer_count: Some(1),
            base_mip_level: level,
            mip_level_count: Some(1),
            ..Default::default()
        })
    };
    (0..layers).map(|f| (0..levels).map(|l| one(f, l)).collect()).collect()
}

impl Tools {
    pub fn new(
        d: &wgpu::Device,
        frame_layout: &wgpu::BindGroupLayout,
        pipeline: impl Fn(&wgpu::PipelineLayout, &'static str) -> wgpu::RenderPipeline,
    ) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let params = entry(
            0,
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: wgpu::BufferSize::new(16),
            },
        );
        let image = |binding, filterable, view_dimension| {
            let sample_type = wgpu::TextureSampleType::Float { filterable };
            entry(binding, wgpu::BindingType::Texture { sample_type, view_dimension, multisampled: false })
        };
        let layout =
            |entries: &[wgpu::BindGroupLayoutEntry]| d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries });
        let flat = wgpu::TextureViewDimension::D2;
        let take_layout = layout(&[params, image(1, false, flat), image(2, false, flat)]);
        let cube_layout = layout(&[
            params,
            image(1, true, wgpu::TextureViewDimension::Cube),
            entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
        ]);
        let make = |l: &wgpu::BindGroupLayout, fs| {
            let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(frame_layout), Some(l)],
                immediate_size: 0,
            });
            pipeline(&pl, fs)
        };
        Self {
            take: make(&take_layout, "fs_face"),
            half: make(&cube_layout, "fs_face_half"),
            blur: make(&cube_layout, "fs_face_blur"),
            none: cube_view(&cube(d, 1, 1, 1), wgpu::TextureViewDimension::CubeArray, None),
            take_layout,
            cube_layout,
        }
    }
}

impl Near {
    pub fn new(d: &wgpu::Device, tools: &Tools, sampler: &wgpu::Sampler, side: u32) -> Self {
        use wgpu::util::DeviceExt;
        let raw_levels = side.ilog2() - 1; // 4 画素まで
        let (all, raw) = (cube(d, side, SLOTS as u32, LEVELS), cube(d, side, 1, raw_levels));
        let attach = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let read = attach | wgpu::TextureUsages::TEXTURE_BINDING;
        let flat = |format, samples, usage| texture(d, [side; 2], format, samples, usage, &[]).create_view(&Default::default());
        let (color, place) = (flat(crate::world::HDR, 1, read), flat(crate::world::HDR, 1, read));
        let stride = 16u32.next_multiple_of(d.limits().min_uniform_buffer_offset_alignment);
        let mut data = vec![0u8; (stride * 6 * LEVELS) as usize];
        for f in 0..6 {
            for l in 0..LEVELS {
                let at = ((f * LEVELS + l) * stride) as usize;
                data[at..at + 4].copy_from_slice(&f.to_le_bytes());
                data[at + 4..at + 8].copy_from_slice(&(l as f32 / (LEVELS - 1) as f32).to_le_bytes());
            }
        }
        let params =
            d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: &data, usage: wgpu::BufferUsages::UNIFORM });
        let bind = |layout, a: &wgpu::TextureView, b: wgpu::BindingResource| {
            d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &params,
                            offset: 0,
                            size: wgpu::BufferSize::new(16),
                        }),
                    },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(a) },
                    wgpu::BindGroupEntry { binding: 2, resource: b },
                ],
            })
        };
        let smooth = || wgpu::BindingResource::Sampler(sampler);
        let whole = wgpu::TextureViewDimension::Cube;
        let texels = |levels: u32| (0..levels).map(|l| u64::from(side >> l).pow(2) * 6 * 8).sum::<u64>();
        Self {
            side,
            all: cube_view(&all, wgpu::TextureViewDimension::CubeArray, None),
            faces: face_views(&all, SLOTS as u32 * 6, LEVELS),
            hdr: flat(crate::world::HDR, crate::world::SAMPLES, attach),
            depth: flat(crate::DEPTH, crate::world::SAMPLES, attach),
            place_depth: flat(crate::DEPTH, 1, attach),
            take: bind(&tools.take_layout, &color, wgpu::BindingResource::TextureView(&place)),
            halves: (0..raw_levels - 1).map(|l| bind(&tools.cube_layout, &cube_view(&raw, whole, Some(l)), smooth())).collect(),
            blur: bind(&tools.cube_layout, &cube_view(&raw, whole, None), smooth()),
            raw: face_views(&raw, 6, raw_levels),
            color,
            place,
            stride,
            slots: vec![Slot::default(); SLOTS],
            // 写し、下ごしらえの立方体、面を描く画面 (色 4 標本 + 1、奥行き 4 標本 + 1、位置)
            bytes: texels(LEVELS) * SLOTS as u64 + texels(raw_levels) + u64::from(side).pow(2) * (8 * 6 + 4 * 5),
        }
    }

    /// 描いた面を立方体に入れる。
    pub fn take(&self, enc: &mut wgpu::CommandEncoder, tools: &Tools, frame: &wgpu::BindGroup, slot: usize, face: usize) {
        for to in [&self.raw[face][0], &self.faces[slot * 6 + face][0]] {
            self.pass(enc, &tools.take, [frame, &self.take], [face, 0], to);
        }
    }

    /// 6 面がそろったら、粗さごとにぼかす。
    pub fn blur(&self, enc: &mut wgpu::CommandEncoder, tools: &Tools, frame: &wgpu::BindGroup, slot: usize) {
        for (l, bind) in self.halves.iter().enumerate() {
            for (face, views) in self.raw.iter().enumerate() {
                self.pass(enc, &tools.half, [frame, bind], [face, 0], &views[l + 1]);
            }
        }
        for level in 1..LEVELS as usize {
            for face in 0..6 {
                self.pass(enc, &tools.blur, [frame, &self.blur], [face, level], &self.faces[slot * 6 + face][level]);
            }
        }
    }

    fn pass(
        &self,
        enc: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        binds: [&wgpu::BindGroup; 2],
        [face, level]: [usize; 2],
        to: &wgpu::TextureView,
    ) {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("near"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: to,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, binds[0], &[]);
        pass.set_bind_group(1, binds[1], &[(face * LEVELS as usize + level) as u32 * self.stride]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(pixels: &[f32]) -> Vec<Candidate> {
        pixels
            .iter()
            .enumerate()
            .map(|(i, p)| Candidate { who: i.to_string(), instance: i as u32, center: Vec3::ZERO, seen: true, pixels: *p })
            .collect()
    }

    // Integrity: INV-019
    #[test]
    fn only_the_largest_get_a_copy_and_the_edge_fades_out() {
        let got = choose(all(&[SMALL * 0.9, 400.0, SMALL * 1.15, 90.0]));
        assert_eq!(got.iter().map(|c| c.0.instance).collect::<Vec<_>>(), [1, 3, 2]);
        assert!(got[0].1 == 1.0 && got[1].1 == 1.0 && (0.4..0.6).contains(&got[2].1), "小さくなるほど空に戻る");
        // 9 番目と入れ替わる所では、どちらの割合も 0 に近い
        let mut near: Vec<f32> = (0..7).map(|i| 200.0 + i as f32).collect();
        near.extend([100.0, 99.9]);
        let got = choose(all(&near));
        assert!(got.len() == 8 && got[7].1 < 0.01 && got[..7].iter().all(|c| c.1 == 1.0));
    }

    #[test]
    fn six_faces_cover_every_direction_once() {
        for (f, u) in FACES {
            assert!(f.dot(u) == 0.0 && FACES.iter().filter(|x| x.0 == f).count() == 1);
        }
        assert_eq!(FACES.iter().map(|f| f.0).sum::<Vec3>(), Vec3::ZERO);
    }
}
