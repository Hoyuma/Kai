//! 世界を描くパス (ADR 0013)。形状は造形の描画と同じものを使う。

mod lamps;

use crate::{DEPTH, Renderer, Stats, Uv, Vertex, near, open, texture};
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec3, Vec4};
use kai_core::geom::texture::{Texture, Wrap, srgb_decode, srgb_encode};
use kai_core::geom::{AlphaMode, Bounds, Image, Material};
use kai_core::world::{Atmosphere, Batch, Frame, LightKind, Quality, View};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use wgpu::util::DeviceExt;

pub(crate) const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const OUT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const LINEAR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
const CASCADES: usize = 4;
pub(crate) const SAMPLES: u32 = 4;
/// 背景として GPU に置く全周画像の幅の上限
const BACKGROUND: usize = 4096;
const WHITE: [u8; 4] = [255; 4];
const FLAT: [u8; 4] = [128, 128, 255, 255];

pub struct WorldScene<'a> {
    pub frame: &'a Frame,
    pub view: View,
    pub quality: Quality,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameData {
    view_proj: [[f32; 4]; 4],
    cascades: [[[f32; 4]; 4]; CASCADES],
    splits: [[f32; 4]; CASCADES],
    eye: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    sun_dir: [f32; 4],
    sun: [f32; 4],
    sh: [[f32; 4]; 9],
    haze: [f32; 4],
    size: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    world: [[f32; 4]; 4],
    normal: [[f32; 4]; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MaterialData {
    base: [f32; 4],
    emissive: [f32; 4],
    params: [f32; 4],
    maps: [f32; 4],
    sets: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LightData {
    place: [f32; 4],
    color: [f32; 4],
    dir: [f32; 4],
}

pub(crate) struct PartTextures {
    bind: wgpu::BindGroup,
    maps: [f32; 2],
    /// [UV1 を使うもの, 画像のあるもの] のビット
    sets: [u32; 2],
}

/// 透け方と裏表で分けた、1 組のパイプライン。[ふつう, 鏡像, 両面]
type Set = [wgpu::RenderPipeline; 3];

struct Sized {
    size: [u32; 2],
    hdr: wgpu::TextureView,
    depth: wgpu::TextureView,
    tone_bind: wgpu::BindGroup,
    gbuffer: wgpu::TextureView,
    gbuffer_depth: wgpu::TextureView,
    raw: wgpu::TextureView,
    ao: wgpu::TextureView,
    open: wgpu::TextureView,
    ao_bind: wgpu::BindGroup,
    blur_bind: wgpu::BindGroup,
    linear: Option<wgpu::Texture>,
}

struct Air {
    key: String,
    env: wgpu::TextureView,
    background: wgpu::TextureView,
    steps: usize,
}

pub(crate) struct World {
    near_tools: near::Tools,
    near: Option<near::Near>,
    open: Option<open::Open>,
    open_data: wgpu::Buffer,
    open_layout: wgpu::BindGroupLayout,
    open_pass: wgpu::RenderPipeline,
    shrink_layout: wgpu::BindGroupLayout,
    shrink: wgpu::RenderPipeline,
    probes: wgpu::Buffer,
    frame_layout: wgpu::BindGroupLayout,
    maps_layout: wgpu::BindGroupLayout,
    light_layout: wgpu::BindGroupLayout,
    image_layout: wgpu::BindGroupLayout,
    ao_layout: wgpu::BindGroupLayout,
    frame: wgpu::Buffer,
    lights: wgpu::Buffer,
    lamps: lamps::Maps,
    lamp: Set,
    lamp_mask: Set,
    ao_params: wgpu::Buffer,
    cascade_bind: wgpu::BindGroup,
    none_bind: wgpu::BindGroup,
    cascade_stride: u32,
    material_layout: wgpu::BindGroupLayout,
    materials: (wgpu::Buffer, wgpu::BindGroup, u64),
    material_stride: u64,
    instances: (wgpu::Buffer, u64),
    visible: (wgpu::Buffer, u64),
    frame_bind: Option<wgpu::BindGroup>,
    opaque: Set,
    mask: Set,
    blend: Set,
    depth: Set,
    shadow: Set,
    shadow_mask: Set,
    open_shadow: Set,
    open_shadow_mask: Set,
    sky: wgpu::RenderPipeline,
    ao: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    tone: wgpu::RenderPipeline,
    linear: wgpu::RenderPipeline,
    shadow_map: (u32, wgpu::TextureView, Vec<wgpu::TextureView>),
    shadow_sampler: wgpu::Sampler,
    env_sampler: wgpu::Sampler,
    clamp: wgpu::Sampler,
    brdf: wgpu::TextureView,
    white: wgpu::TextureView,
    flat: wgpu::TextureView,
    no_ao: wgpu::TextureView,
    samplers: HashMap<[Wrap; 2], wgpu::Sampler>,
    sized: Option<Sized>,
    air: Option<Air>,
    /// いま GPU にある配置
    loaded: u64,
    /// `loaded` の配置と材質の印。番号が変わっても、中身が同じなら同じ
    content: u64,
    /// `loaded` の配置の、世界での [中心 x, y, z, 半径]
    spheres: Vec<Vec4>,
    timer: Option<(wgpu::QuerySet, wgpu::Buffer, wgpu::Buffer)>,
}

/// 見る所。カメラか、写しの面の 1 つ
struct Eye {
    at: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    /// 横と縦の画角の tan
    tan: [f32; 2],
    near: f32,
    size: [u32; 2],
    exposure_ev: f32,
    /// あれば、[半径, 目の高さ] (m) で平らに写す
    flat: Option<[f32; 2]>,
}

impl Eye {
    fn of(v: &View, size: [u32; 2]) -> Self {
        let ty = (v.yfov * 0.5).tan();
        Self {
            at: v.pose.w_axis.truncate(),
            right: v.pose.x_axis.truncate(),
            up: v.pose.y_axis.truncate(),
            forward: -v.pose.z_axis.truncate(),
            tan: [ty * size[0] as f32 / size[1] as f32, ty],
            near: v.near,
            size,
            exposure_ev: v.exposure_ev,
            flat: None,
        }
    }
    fn face(at: Vec3, (forward, up): (Vec3, Vec3), side: u32) -> Self {
        Self { at, right: forward.cross(up), up, forward, tan: [1.0; 2], near: 0.05, size: [side; 2], exposure_ev: 0.0, flat: None }
    }
    /// 奥行きを反転し、奥の限界を置かない。遠くの山までちらつかない
    fn view_proj(&self) -> Mat4 {
        let [tx, ty] = self.tan;
        if let Some([r, lift]) = self.flat {
            // 中心の手前 2 km から奥 2 km まで
            let row = |v: Vec3, k: f32, add: f32| (v * k).extend(add - v.dot(self.at) * k);
            return Mat4::from_cols(
                row(self.right, 1.0 / r, 0.0),
                row(self.up, 1.0 / r, 0.0),
                row(self.forward, -1.0 / 4000.0, 0.5 + lift / 4000.0),
                Vec4::W,
            )
            .transpose();
        }
        let proj =
            Mat4::from_cols_array(&[1.0 / tx, 0.0, 0.0, 0.0, 0.0, 1.0 / ty, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, self.near, 0.0]);
        let pose = Mat4::from_cols(self.right.extend(0.0), self.up.extend(0.0), (-self.forward).extend(0.0), self.at.extend(1.0));
        proj * pose.inverse()
    }
    /// 視野の内側を向いた 4 面
    fn planes(&self) -> [Vec3; 4] {
        let [tx, ty] = self.tan;
        [self.forward * tx + self.right, self.forward * tx - self.right, self.forward * ty + self.up, self.forward * ty - self.up]
            .map(Vec3::normalize)
    }
    /// 1 m 先での 1 画素の大きさ
    fn pixel(&self) -> f32 {
        2.0 * self.tan[1] / self.size[1] as f32
    }
}

/// 1 つの見る所から描くもの
#[derive(Default)]
struct Picked {
    visible: Vec<u32>,
    materials: Vec<MaterialData>,
    main: Vec<Draw>,
    shadow: [Vec<Draw>; CASCADES],
    glass: Vec<Draw>,
    seen: u32,
}

/// 1 つの見る所を描くのに要るもの
#[derive(Clone, Copy)]
struct Shot<'a> {
    w: &'a World,
    frame: &'a Frame,
    picked: &'a Picked,
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    /// 見えるもの全部
    View,
    /// 灯の影。画面外の物も含め、元の形で描く。
    Lamp,
    /// 影の地図だけ。向きでは省かない
    Maps { coarse: bool },
    /// 地形と道路と、置いた床だけ。影はすべての物が落とす
    Ground,
    /// 地面のほかの物だけ。平らに写す範囲で選ぶ
    Objects,
}

/// 何をどう選ぶか
struct Choice<'a> {
    eye: &'a Eye,
    casts: &'a [Cascade; CASCADES],
    what: What,
    /// 影も描くか
    shadows: bool,
    /// 写しを撮る物。自分は写さないが、影は落とす
    hidden: Option<u32>,
    /// 置いた物の番号 → 使う写しの番号 + 1
    slots: HashMap<u32, u32>,
}

/// 1 回の描画命令
struct Draw {
    key: usize,
    /// 0 が元の形、1 が遠くの形
    level: usize,
    part: usize,
    material: u32,
    pipeline: usize,
    alpha: AlphaMode,
    from: u32,
    to: u32,
}

fn half(v: f32) -> u16 {
    // 非負の有限値だけを扱う
    let v = v.clamp(0.0, 65504.0);
    if v < 6.103_515_6e-5 {
        return (v * 16_777_216.0 + 0.5) as u16;
    }
    let b = v.to_bits() + 0x1000;
    ((b >> 13) - (112 << 10)) as u16
}

fn view(t: &wgpu::Texture) -> wgpu::TextureView {
    t.create_view(&Default::default())
}

impl World {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("world.wgsl"));
        use wgpu::ShaderStages as St;
        let both = St::VERTEX_FRAGMENT;
        let buffer = |binding, ty, dynamic, size: usize| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: both,
            ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: dynamic, min_binding_size: wgpu::BufferSize::new(size as u64) },
            count: None,
        };
        let uniform = |binding, dynamic, size| buffer(binding, wgpu::BufferBindingType::Uniform, dynamic, size);
        let storage = |binding, size| wgpu::BindGroupLayoutEntry {
            visibility: St::VERTEX,
            ..buffer(binding, wgpu::BufferBindingType::Storage { read_only: true }, false, size)
        };
        let image = |binding, sample_type, view_dimension, multisampled| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: St::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type, view_dimension, multisampled },
            count: None,
        };
        let smooth = wgpu::TextureSampleType::Float { filterable: true };
        let exact = wgpu::TextureSampleType::Float { filterable: false };
        let d2 = wgpu::TextureViewDimension::D2;
        let sampler =
            |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: St::FRAGMENT, ty: wgpu::BindingType::Sampler(ty), count: None };
        let filtering = wgpu::SamplerBindingType::Filtering;
        let layout = |entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries })
        };

        let frame_layout = layout(&[uniform(0, false, size_of::<FrameData>()), storage(1, size_of::<Instance>()), storage(2, 4)]);
        let maps_layout =
            layout(&(1..=10).map(|i| if i % 2 == 1 { image(i, smooth, d2, false) } else { sampler(i, filtering) }).collect::<Vec<_>>());
        let light_layout = layout(&[
            image(0, wgpu::TextureSampleType::Depth, wgpu::TextureViewDimension::D2Array, false),
            sampler(1, wgpu::SamplerBindingType::Comparison),
            image(2, smooth, d2, false),
            image(3, smooth, d2, false),
            sampler(4, filtering),
            image(5, smooth, d2, false),
            sampler(6, filtering),
            uniform(7, false, size_of::<[LightData; 64]>()),
            image(8, exact, d2, false),
            uniform(9, false, size_of::<[[f32; 4]; near::SLOTS]>()),
            image(10, smooth, wgpu::TextureViewDimension::CubeArray, false),
            image(11, exact, d2, false),
            image(12, wgpu::TextureSampleType::Depth, wgpu::TextureViewDimension::CubeArray, false),
        ]);
        let cascade_layout = layout(&[uniform(0, true, 16)]);
        let material_layout = layout(&[uniform(0, true, size_of::<MaterialData>())]);
        let image_layout = layout(&[image(0, exact, d2, true)]);
        let ao_layout = layout(&[image(0, exact, d2, false), uniform(1, false, 16)]);

        let pl = |groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: groups, immediate_size: 0 })
        };
        let main_pl = pl(&[Some(&frame_layout), Some(&maps_layout), Some(&light_layout), Some(&material_layout)]);
        // 途中の組を省くと、DX12 で隣の組のテクスチャを読んだ。使わない所にも空の組を置く
        let none_layout = layout(&[]);
        let none_bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &none_layout, entries: &[] });
        let depth_pl = pl(&[Some(&frame_layout), Some(&maps_layout), Some(&none_layout), Some(&material_layout)]);
        let shadow_pl = pl(&[Some(&frame_layout), Some(&maps_layout), Some(&cascade_layout), Some(&material_layout)]);
        let sky_pl = pl(&[Some(&frame_layout), Some(&none_layout), Some(&light_layout)]);
        let ao_pl = pl(&[Some(&frame_layout), Some(&ao_layout)]);
        let tone_pl = pl(&[Some(&frame_layout), Some(&image_layout)]);

        let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
        let uv_attrs = wgpu::vertex_attr_array![2 => Float32x2, 3 => Float32x2];
        struct Kind<'a> {
            layout: &'a wgpu::PipelineLayout,
            vs: &'a str,
            fs: Option<&'a str>,
            format: Option<wgpu::TextureFormat>,
            samples: u32,
            /// (書く, 比べ方)
            depth: Option<(bool, wgpu::CompareFunction)>,
            stored: wgpu::TextureFormat,
            blend: Option<wgpu::BlendState>,
            coverage: bool,
            bias: wgpu::DepthBiasState,
            mesh: bool,
        }
        let row = |stride: usize, attributes| {
            Some(wgpu::VertexBufferLayout { array_stride: stride as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes })
        };
        let mesh_buffers = [row(size_of::<Vertex>(), &attrs), row(size_of::<Uv>(), &uv_attrs)];
        let make = |k: &Kind, front_face, cull_mode| {
            let targets = [k.format.map(|format| wgpu::ColorTargetState { format, blend: k.blend, write_mask: wgpu::ColorWrites::ALL })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(k.fs.unwrap_or(k.vs)),
                layout: Some(k.layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(k.vs),
                    compilation_options: Default::default(),
                    buffers: if k.mesh { &mesh_buffers } else { &[] },
                },
                primitive: wgpu::PrimitiveState { front_face, cull_mode, ..Default::default() },
                depth_stencil: k.depth.map(|(write, compare)| wgpu::DepthStencilState {
                    format: k.stored,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: k.bias,
                }),
                multisample: wgpu::MultisampleState { count: k.samples, alpha_to_coverage_enabled: k.coverage, ..Default::default() },
                fragment: k.fs.map(|f| wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(f),
                    compilation_options: Default::default(),
                    targets: if k.format.is_some() { &targets } else { &[] },
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        use wgpu::CompareFunction::{GreaterEqual, LessEqual};
        use wgpu::FrontFace::{Ccw, Cw};
        let back = Some(wgpu::Face::Back);
        let set = |k: Kind| -> Set { [make(&k, Ccw, back), make(&k, Cw, back), make(&k, Ccw, None)] };
        let main = |blend, write, coverage| Kind {
            layout: &main_pl,
            vs: "vs_mesh",
            fs: Some("fs_mesh"),
            format: Some(HDR),
            samples: SAMPLES,
            depth: Some((write, GreaterEqual)),
            stored: DEPTH,
            blend,
            coverage,
            bias: Default::default(),
            mesh: true,
        };
        let shadow = |fs| Kind {
            layout: &shadow_pl,
            vs: "vs_shadow",
            fs,
            format: None,
            samples: 1,
            depth: Some((true, LessEqual)),
            stored: DEPTH,
            blend: None,
            coverage: false,
            bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            mesh: true,
        };
        let full = |layout: &wgpu::PipelineLayout, fs: &str, format, samples, depth| {
            make(
                &Kind {
                    layout,
                    vs: "vs_full",
                    fs: Some(fs),
                    format: Some(format),
                    samples,
                    depth,
                    stored: DEPTH,
                    blend: None,
                    coverage: false,
                    bias: Default::default(),
                    mesh: false,
                },
                Ccw,
                None,
            )
        };

        let near_tools = near::Tools::new(device, &frame_layout, |layout, fs| full(layout, fs, HDR, 1, None));

        let open_layout = layout(&[
            image(0, exact, d2, false),
            uniform(1, false, size_of::<open::OpenData>()),
            image(2, wgpu::TextureSampleType::Depth, wgpu::TextureViewDimension::D2Array, false),
            sampler(3, wgpu::SamplerBindingType::Comparison),
            image(4, smooth, wgpu::TextureViewDimension::D2Array, false),
            image(5, exact, wgpu::TextureViewDimension::D2Array, false),
            sampler(6, filtering),
        ]);
        let shrink_layout = layout(&[image(0, smooth, d2, false), sampler(1, filtering)]);
        let shrink = full(&pl(&[Some(&frame_layout), Some(&shrink_layout)]), "fs_shrink", HDR, 1, None);
        let open_pl = pl(&[Some(&frame_layout), Some(&open_layout)]);
        let open_pass = full(&open_pl, "fs_open", HDR, 1, None);

        let empty = |size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: size as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let align = u64::from(device.limits().min_uniform_buffer_offset_alignment);
        let cascade_stride = 16u64.next_multiple_of(align);
        let mut ids = vec![0u8; cascade_stride as usize * CASCADES];
        for k in 0..CASCADES {
            ids[k * cascade_stride as usize] = k as u8;
        }
        let cascade_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &ids,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let cascade_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &cascade_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &cascade_buffer,
                    offset: 0,
                    size: wgpu::BufferSize::new(16),
                }),
            }],
        });
        let material_stride = (size_of::<MaterialData>() as u64).next_multiple_of(align);
        let one = |px: &[u8], format| {
            let size = wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 };
            view(&device.create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: None,
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                Default::default(),
                px,
            ))
        };
        const LUT: usize = 64;
        let table: Vec<[u16; 4]> = kai_core::geom::sky::brdf_table(LUT).iter().map(|v| [half(v[0]), half(v[1]), 0, 0]).collect();
        let brdf = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("brdf"),
                size: wgpu::Extent3d { width: LUT as u32, height: LUT as u32, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            Default::default(),
            bytemuck::cast_slice(&table),
        );
        let linear_sampler = |u| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: u,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            })
        };
        let timer = device.features().contains(wgpu::Features::TIMESTAMP_QUERY).then(|| {
            (
                device.create_query_set(&wgpu::QuerySetDescriptor { label: None, ty: wgpu::QueryType::Timestamp, count: 6 }),
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size: wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT * 3,
                    usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                }),
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size: 48,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
            )
        });
        let premultiplied = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let depth_kind = Kind { layout: &depth_pl, fs: Some("fs_depth"), samples: 1, ..main(None, true, false) };
        Self {
            opaque: set(main(None, true, false)),
            mask: set(main(None, true, true)),
            blend: set(main(premultiplied, false, false)),
            depth: set(depth_kind),
            lamps: lamps::Maps::new(device, 1, 0),
            lamp: set(Kind { vs: "vs_lamp", ..shadow(None) }),
            lamp_mask: set(Kind { vs: "vs_lamp", ..shadow(Some("fs_shadow_mask")) }),
            shadow: set(shadow(None)),
            shadow_mask: set(shadow(Some("fs_shadow_mask"))),
            open_shadow: set(Kind { stored: open::FORMAT, ..shadow(None) }),
            open_shadow_mask: set(Kind { stored: open::FORMAT, ..shadow(Some("fs_shadow_mask")) }),
            sky: full(&sky_pl, "fs_sky", HDR, SAMPLES, Some((false, GreaterEqual))),
            ao: full(&ao_pl, "fs_ao", HDR, 1, None),
            blur: full(&ao_pl, "fs_ao_blur", HDR, 1, None),
            tone: full(&tone_pl, "fs_tone", OUT, 1, None),
            linear: full(&tone_pl, "fs_linear", LINEAR, 1, None),
            frame: empty(size_of::<FrameData>(), wgpu::BufferUsages::UNIFORM),
            lights: empty(size_of::<[LightData; 64]>(), wgpu::BufferUsages::UNIFORM),
            ao_params: empty(16, wgpu::BufferUsages::UNIFORM),
            near_tools,
            near: None,
            open: None,
            open_data: empty(size_of::<open::OpenData>(), wgpu::BufferUsages::UNIFORM),
            open_layout,
            open_pass,
            shrink_layout,
            shrink,
            probes: empty(size_of::<[[f32; 4]; near::SLOTS]>(), wgpu::BufferUsages::UNIFORM),
            cascade_bind,
            none_bind,
            cascade_stride: cascade_stride as u32,
            materials: material_buffer(device, &material_layout, material_stride, 64),
            material_layout,
            material_stride,
            instances: (empty(64 * size_of::<Instance>(), wgpu::BufferUsages::STORAGE), 64),
            visible: (empty(64 * 4, wgpu::BufferUsages::STORAGE), 64),
            frame_bind: None,
            shadow_map: shadow_map(device, 64),
            shadow_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                compare: Some(LessEqual),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            env_sampler: linear_sampler(wgpu::AddressMode::Repeat),
            clamp: linear_sampler(wgpu::AddressMode::ClampToEdge),
            brdf: view(&brdf),
            white: one(&WHITE, wgpu::TextureFormat::Rgba8Unorm),
            flat: one(&FLAT, wgpu::TextureFormat::Rgba8Unorm),
            no_ao: one(bytemuck::cast_slice(&[half(1.0); 4]), HDR),
            samplers: HashMap::new(),
            sized: None,
            air: None,
            loaded: 0,
            content: 0,
            spheres: vec![],
            timer,
            frame_layout,
            maps_layout,
            light_layout,
            image_layout,
            ao_layout,
        }
    }

    fn resize(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        if self.sized.as_ref().is_some_and(|s| s.size == size) {
            return;
        }
        let attach = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let read = attach | wgpu::TextureUsages::TEXTURE_BINDING;
        let small = size.map(|v| v.div_ceil(2));
        let hdr = view(&texture(device, size, HDR, SAMPLES, read, &[]));
        let [gbuffer, raw, ao, open] = [0; 4].map(|_| view(&texture(device, small, HDR, 1, read, &[])));
        let from = |v: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.ao_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(v) },
                    wgpu::BindGroupEntry { binding: 1, resource: self.ao_params.as_entire_binding() },
                ],
            })
        };
        self.sized = Some(Sized {
            size,
            tone_bind: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.image_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&hdr) }],
            }),
            hdr,
            depth: view(&texture(device, size, DEPTH, SAMPLES, attach, &[])),
            gbuffer_depth: view(&texture(device, small, DEPTH, 1, attach, &[])),
            ao_bind: from(&gbuffer),
            blur_bind: from(&raw),
            gbuffer,
            raw,
            ao,
            open,
            linear: None,
        });
    }

    fn set_air(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, a: &Atmosphere) {
        if self.air.as_ref().is_some_and(|x| x.key == a.key) {
            return;
        }
        let upload = |levels: &[&kai_core::geom::sky::EnvMap]| {
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("env"),
                size: wgpu::Extent3d { width: levels[0].width as u32, height: levels[0].height as u32, depth_or_array_layers: 1 },
                mip_level_count: levels.len() as u32,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            for (k, l) in levels.iter().enumerate() {
                let px: Vec<[u16; 4]> = l.data.iter().map(|c| [half(c[0]), half(c[1]), half(c[2]), half(1.0)]).collect();
                write_level(queue, &t, k as u32, [l.width as u32, l.height as u32], 8, bytemuck::cast_slice(&px));
            }
            view(&t)
        };
        // 段の大きさが半分ずつになっている所までを使う
        let first = a.lighting.specular[0].width;
        let levels: Vec<_> = a.lighting.specular.iter().enumerate().take_while(|(k, l)| l.width == first >> k).map(|(_, l)| l).collect();
        self.air = Some(Air {
            key: a.key.clone(),
            env: upload(&levels),
            background: upload(&[&a.background.fit(BACKGROUND)]),
            steps: levels.len(),
        });
    }

    fn sampler(&mut self, device: &wgpu::Device, wrap: [Wrap; 2]) -> wgpu::Sampler {
        self.samplers
            .entry(wrap)
            .or_insert_with(|| {
                let mode = |w| match w {
                    Wrap::Repeat => wgpu::AddressMode::Repeat,
                    Wrap::Clamp => wgpu::AddressMode::ClampToEdge,
                    Wrap::Mirror => wgpu::AddressMode::MirrorRepeat,
                };
                device.create_sampler(&wgpu::SamplerDescriptor {
                    address_mode_u: mode(wrap[0]),
                    address_mode_v: mode(wrap[1]),
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    mipmap_filter: wgpu::MipmapFilterMode::Linear,
                    anisotropy_clamp: 8,
                    ..Default::default()
                })
            })
            .clone()
    }
}

/// 画面での半径がこの画素数より小さい物は、遠くの形で描く
const FAR_PIXELS: f32 = 55.0;

/// 元の形と、あれば遠くの形。
fn levels(b: &Batch) -> impl Iterator<Item = (&String, &Arc<kai_core::geom::Model>)> {
    std::iter::once((&b.key, &b.model)).chain(b.far.as_ref().map(|(k, m)| (k, m)))
}
fn level_key(b: &Batch, level: usize) -> &String {
    match &b.far {
        Some((k, _)) if level == 1 => k,
        _ => &b.key,
    }
}

fn material_buffer(d: &wgpu::Device, layout: &wgpu::BindGroupLayout, stride: u64, n: u64) -> (wgpu::Buffer, wgpu::BindGroup, u64) {
    let b = d.create_buffer(&wgpu::BufferDescriptor {
        label: Some("materials"),
        size: stride * n,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &b,
                offset: 0,
                size: wgpu::BufferSize::new(size_of::<MaterialData>() as u64),
            }),
        }],
    });
    (b, bind, n)
}

fn shadow_map(d: &wgpu::Device, side: u32) -> (u32, wgpu::TextureView, Vec<wgpu::TextureView>) {
    let t = d.create_texture(&wgpu::TextureDescriptor {
        label: Some("cascades"),
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: CASCADES as u32 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH,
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
    (side, view(&t), (0..CASCADES as u32).map(layer).collect())
}

fn write_level(q: &wgpu::Queue, t: &wgpu::Texture, level: u32, size: [u32; 2], texel: u32, data: &[u8]) {
    q.write_texture(
        wgpu::TexelCopyTextureInfo { texture: t, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        data,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size[0] * texel), rows_per_image: None },
        wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
    );
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Use {
    /// sRGB の色。`true` なら切り抜きの面積を保つ
    Color(bool),
    Data,
    Normal,
}

/// 縮小した画像の列。色は線形に直してから平均する。
fn mip_chain(img: &Image, how: Use) -> Vec<(u32, u32, Vec<u8>)> {
    let decode: Vec<f32> = (0..256).map(|i| srgb_decode(i as f32 / 255.0)).collect();
    // 線形 → sRGB の表。4096 段あれば 8 ビットに直しても誤差は 1 段まで
    let encode: Vec<u8> = (0..4097).map(|i| (srgb_encode(i as f32 / 4096.0) * 255.0 + 0.5) as u8).collect();
    let mut out = vec![(img.width, img.height, img.rgba.clone())];
    let coverage =
        |px: &[u8], k: f32| px.as_chunks::<4>().0.iter().filter(|p| f32::from(p[3]) * k >= 127.5).count() as f32 / (px.len() / 4) as f32;
    let want = coverage(&img.rgba, 1.0);
    loop {
        let (w, h, src) = out.last().expect("one");
        let (w, h) = (*w, *h);
        if w == 1 && h == 1 {
            break;
        }
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut dst = Vec::with_capacity((nw * nh * 4) as usize);
        for y in 0..nh {
            for x in 0..nw {
                let at = |dx: u32, dy: u32| (((y * 2 + dy).min(h - 1) * w + (x * 2 + dx).min(w - 1)) * 4) as usize;
                let px = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                match how {
                    Use::Color(_) => {
                        for c in 0..3 {
                            let v = px.iter().map(|p| decode[src[p + c] as usize]).sum::<f32>() * 0.25;
                            dst.push(encode[(v * 4096.0 + 0.5) as usize]);
                        }
                        dst.push((px.iter().map(|p| u32::from(src[p + 3])).sum::<u32>().div_ceil(4)) as u8);
                    }
                    Use::Data => (0..4).for_each(|c| dst.push(((px.iter().map(|p| u32::from(src[p + c])).sum::<u32>() + 2) / 4) as u8)),
                    Use::Normal => {
                        let n: Vec3 = px.iter().map(|p| Vec3::from_array([0, 1, 2].map(|c| f32::from(src[p + c]) / 127.5 - 1.0))).sum();
                        let n = n.normalize_or(Vec3::Z);
                        dst.extend(n.to_array().map(|v| ((v * 0.5 + 0.5) * 255.0 + 0.5) as u8));
                        dst.push(255);
                    }
                }
            }
        }
        if how == Use::Color(true) && nw * nh > 16 {
            // 縮めるほど細い葉が消えるので、残る面積が元と同じになるよう透け方を直す
            let (mut lo, mut hi) = (0.25f32, 8.0f32);
            for _ in 0..12 {
                let k = (lo + hi) * 0.5;
                if coverage(&dst, k) < want { lo = k } else { hi = k }
            }
            dst.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = (f32::from(p[3]) * hi).ceil().min(255.0) as u8);
        }
        out.push((nw, nh, dst));
    }
    out
}

fn material_data(m: &Material, t: Option<&PartTextures>) -> MaterialData {
    let alpha = match m.world_alpha_mode() {
        AlphaMode::Opaque => 0.0,
        AlphaMode::Mask => 1.0,
        AlphaMode::Blend => 2.0,
    };
    let (maps, sets) = t.map_or(([1.0, 1.0], [0, 0]), |t| (t.maps, t.sets));
    MaterialData {
        base: m.base_color,
        emissive: [m.emissive[0], m.emissive[1], m.emissive[2], alpha],
        params: [m.metallic, m.roughness, m.clearcoat, m.clearcoat_roughness],
        maps: [maps[0], maps[1], m.world_opacity().unwrap_or(0.0), m.transmission.unwrap_or(0.0)],
        sets: [sets[0], sets[1], 0, 0],
    }
}

/// 影を落とす範囲 1 段分。
struct Cascade {
    matrix: Mat4,
    start: f32,
    center: Vec3,
    axes: [Vec3; 3],
    radius: f32,
    texel: f32,
    end: f32,
}

impl Cascade {
    fn sees(&self, s: Vec4) -> bool {
        let d = s.truncate() - self.center;
        // 影の地図で 1 画素に満たない物は飛ばす
        s.w > self.texel * 0.5
            && d.dot(self.axes[0]).abs() < self.radius + s.w
            && d.dot(self.axes[1]).abs() < self.radius + s.w
            && d.dot(self.axes[2]) > -(self.radius * 2.0 + s.w)
    }
}

/// 球を包む光の箱。球なので、向きを変えても大きさが変わらない。
fn cast(c: Vec3, radius: f32, [start, end]: [f32; 2], sun: Vec3, side: u32) -> Cascade {
    let x = Vec3::Y.cross(sun).try_normalize().unwrap_or(Vec3::X);
    let y = sun.cross(x);
    let texel = radius * 2.0 / side as f32;
    // 画素の刻みに合わせて動かし、カメラを動かしたときに影の縁が揺れるのを防ぐ
    let snap = |v: f32| (v / texel).round() * texel;
    let center = x * snap(c.dot(x)) + y * snap(c.dot(y)) + sun * c.dot(sun);
    let reach = radius * 2.0;
    let matrix = Mat4::from_cols(
        Vec3::new(x.x / radius, y.x / radius, -sun.x * 0.5 / reach).extend(0.0),
        Vec3::new(x.y / radius, y.y / radius, -sun.y * 0.5 / reach).extend(0.0),
        Vec3::new(x.z / radius, y.z / radius, -sun.z * 0.5 / reach).extend(0.0),
        Vec3::new(-x.dot(center) / radius, -y.dot(center) / radius, 0.5 + sun.dot(center) * 0.5 / reach).extend(1.0),
    );
    Cascade { matrix, start, center, axes: [x, y, sun], radius, texel, end }
}

/// 視野を距離で分け、それぞれを包む球に光の箱を合わせる。
fn cascades(eye: Vec3, forward: Vec3, tan: [f32; 2], far: f32, sun: Vec3, side: u32) -> [Cascade; CASCADES] {
    let spread = tan[0] * tan[0] + tan[1] * tan[1];
    let cut = |k: usize| {
        let t = k as f32 / CASCADES as f32;
        0.97 * 0.5 * (far / 0.5).powf(t) + 0.03 * far * t
    };
    std::array::from_fn(|k| {
        let (a, b) = (if k == 0 { 0.0 } else { cut(k) }, cut(k + 1));
        // 手前と奥の角の両方に接する球。中心が奥を越えるなら奥の面に置く
        let mid = ((a + b) * 0.5 * (1.0 + spread)).min(b);
        let radius = ((b - mid).powi(2) + b * b * spread).sqrt().max(0.5);
        // 段の境目では、手前の段の終わり 12% にも次の段を混ぜている
        cast(eye + forward * mid, radius, [a * 0.88, b], sun, side)
    })
}

/// 写しの 6 面で共有する影。どの面から見ても、同じ距離までを包む。
fn cascades_around(at: Vec3, far: f32, sun: Vec3, side: u32) -> [Cascade; CASCADES] {
    [0.01, 0.05, 0.25, 1.0].map(|k| {
        let end = (far * k).max(4.0);
        cast(at, end * 3f32.sqrt(), [0.0, end], sun, side)
    })
}

/// この物の影が、この段の見える範囲に届くことがあるか。
/// 物の球を光の進む向きへどこまでも伸ばし、視野のどれか 1 面の外から出られないなら、描かなくても絵は変わらない。
fn can_shade(eye: Vec3, forward: Vec3, planes: &[Vec3; 4], c: &Cascade, s: Vec4) -> bool {
    let (d, away) = (s.truncate() - eye, -c.axes[2]);
    let enters = |n: Vec3, from: f32| d.dot(n) - from > -s.w || away.dot(n) > 0.0;
    planes.iter().all(|n| enters(*n, 0.0)) && enters(forward, c.start) && enters(-forward, -c.end)
}

fn material_of<'a>(b: &'a Batch, own: &'a Material) -> &'a Material {
    b.materials.iter().find(|m| m.name == own.name).unwrap_or(own)
}

/// 床のように平らか。高さが、広さの 2% に満たない。
fn is_floor(own: Option<Bounds>, world: Mat4) -> bool {
    let Some(own) = own else { return false };
    let c = own.corners().map(|c| world.transform_point3(c));
    let size = c.iter().copied().fold(Vec3::MIN, Vec3::max) - c.iter().copied().fold(Vec3::MAX, Vec3::min);
    size.y < 0.02 * size.x.max(size.z)
}

/// 周りが映って見える材質か。粗さの画像があるときは、滑らかな所を含むかもしれないとみなす。
fn glossy(m: &Material, t: Option<&PartTextures>) -> bool {
    m.roughness < 0.5 || m.clearcoat > 0.0 || t.is_some_and(|t| t.sets[1] & 2 != 0)
}

fn stamps(w: &World, begin: Option<u32>, end: Option<u32>) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
    w.timer.as_ref().filter(|_| begin.is_some() || end.is_some()).map(|t| wgpu::RenderPassTimestampWrites {
        query_set: &t.0,
        beginning_of_pass_write_index: begin,
        end_of_pass_write_index: end,
    })
}
fn depth_to(view: &wgpu::TextureView, clear: f32, store: wgpu::StoreOp) -> Option<wgpu::RenderPassDepthStencilAttachment<'_>> {
    Some(wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store }),
        stencil_ops: None,
    })
}
fn color_to<'a>(view: &'a wgpu::TextureView, resolve_target: Option<&'a wgpu::TextureView>) -> Option<wgpu::RenderPassColorAttachment<'a>> {
    Some(wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target,
        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
    })
}

/// 視野に入る球か。`planes` は内側を向いた 4 面 (手前と奥は見ない)。
fn in_view(eye: Vec3, planes: &[Vec3; 4], s: Vec4) -> bool {
    let d = s.truncate() - eye;
    planes.iter().all(|n| d.dot(*n) > -s.w)
}

impl Renderer {
    /// テクスチャを GPU へ送る。予算を超えるなら、係数だけで描いて理由を返す。
    fn upload_textures(&mut self, w: &mut World, key: &str, model: &kai_core::geom::Model) -> Result<(), String> {
        if self.models[key].parts.iter().all(|p| p.textures.is_some()) {
            return Ok(());
        }
        let mut need: HashMap<(*const Image, Use), Arc<Image>> = HashMap::new();
        let uses = |p: &kai_core::geom::Part| {
            let mask = p.material.alpha_mode == AlphaMode::Mask;
            [Use::Color(mask), Use::Data, Use::Normal, Use::Data, Use::Color(false)]
        };
        for p in &model.parts {
            for (t, u) in p.textures.all().into_iter().zip(uses(p)) {
                if let Some(t) = t {
                    need.insert((Arc::as_ptr(&t.image), u), t.image.clone());
                }
            }
        }
        let bytes: u64 = need.values().map(|i| i.rgba.len() as u64 * 4 / 3).sum();
        let max = self.device.limits().max_texture_dimension_2d;
        let fits = if need.values().any(|i| i.width > max || i.height > max) {
            Err("画像が GPU の上限より大きいです".into())
        } else {
            self.reserve(bytes)
        };
        let failed = fits.err();
        let views: HashMap<(*const Image, Use), wgpu::TextureView> = if failed.is_some() {
            HashMap::new()
        } else {
            // 縮小は画像ごとに独立なので、並べて作る
            let list: Vec<_> = need.into_iter().map(|((p, u), i)| (p as usize, u, i)).collect();
            let chains: Vec<_> = std::thread::scope(|s| {
                let jobs: Vec<_> = list.iter().map(|(_, u, i)| s.spawn(|| mip_chain(i, *u))).collect();
                jobs.into_iter().map(|j| j.join().expect("mip")).collect()
            });
            list.iter()
                .zip(chains)
                .map(|((p, u, i), levels)| {
                    let t = self.device.create_texture(&wgpu::TextureDescriptor {
                        label: None,
                        size: wgpu::Extent3d { width: i.width, height: i.height, depth_or_array_layers: 1 },
                        mip_level_count: levels.len() as u32,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: if matches!(u, Use::Color(_)) {
                            wgpu::TextureFormat::Rgba8UnormSrgb
                        } else {
                            wgpu::TextureFormat::Rgba8Unorm
                        },
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    });
                    for (k, (w, h, px)) in levels.iter().enumerate() {
                        write_level(&self.queue, &t, k as u32, [*w, *h], 4, px);
                    }
                    ((*p as *const Image, *u), view(&t))
                })
                .collect()
        };
        let used: Vec<&kai_core::geom::Part> = model.parts.iter().filter(|p| !p.mesh.indices.is_empty()).collect();
        let mut made = Vec::new();
        for p in used {
            let slots = p.textures.all();
            let find = |i: usize, t: &Option<Texture>| t.as_ref().and_then(|t| views.get(&(Arc::as_ptr(&t.image), uses(p)[i])));
            let samplers: Vec<wgpu::Sampler> =
                slots.iter().map(|t| w.sampler(&self.device, t.as_ref().map_or([Wrap::Repeat; 2], |t| t.wrap))).collect();
            let entries: Vec<_> = slots
                .iter()
                .enumerate()
                .flat_map(|(i, t)| {
                    let v = find(i, t).unwrap_or(if i == 2 { &w.flat } else { &w.white });
                    [
                        wgpu::BindGroupEntry { binding: i as u32 * 2 + 1, resource: wgpu::BindingResource::TextureView(v) },
                        wgpu::BindGroupEntry { binding: i as u32 * 2 + 2, resource: wgpu::BindingResource::Sampler(&samplers[i]) },
                    ]
                })
                .collect();
            let bits =
                |f: &dyn Fn(usize, &Option<Texture>) -> bool| slots.iter().enumerate().fold(0, |b, (i, t)| b | (u32::from(f(i, t)) << i));
            made.push(PartTextures {
                bind: self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &w.maps_layout, entries: &entries }),
                maps: [slots[2].as_ref().map_or(1.0, |t| t.strength), slots[3].as_ref().map_or(1.0, |t| t.strength)],
                sets: [bits(&|_, t| t.as_ref().is_some_and(|t| t.uv1)), bits(&|i, t| find(i, t).is_some())],
            });
        }
        let g = self.models.get_mut(key).expect("uploaded");
        if failed.is_none() {
            g.bytes += bytes;
        }
        g.parts.iter_mut().zip(made).for_each(|(p, t)| p.textures = Some(t));
        match failed {
            Some(e) => Err(format!("テクスチャなしで描いています: {e}")),
            None => Ok(()),
        }
    }

    /// 世界を描く。`resize` した大きさの画面へ書き、描けなかったものを返す。
    pub fn render_world(&mut self, scene: &WorldScene) -> Vec<String> {
        let mut w = self.world.take().unwrap_or_else(|| World::new(&self.device, &self.queue));
        let r = self.draw_world(&mut w, scene, false);
        self.world = Some(w);
        r
    }

    /// 露出前の線形の値も残す。
    pub(crate) fn render_world_linear(&mut self, scene: &WorldScene) -> (Vec<String>, wgpu::Texture) {
        let mut w = self.world.take().unwrap_or_else(|| World::new(&self.device, &self.queue));
        let r = self.draw_world(&mut w, scene, true);
        let t = w.sized.as_ref().and_then(|s| s.linear.clone()).expect("drawn");
        self.world = Some(w);
        (r, t)
    }

    fn draw_world(&mut self, w: &mut World, scene: &WorldScene, linear: bool) -> Vec<String> {
        self.frame += 1;
        let frame = scene.frame;
        let mut problems = Vec::new();
        // 使うものを先に全部「使用中」にして、送っている途中で互いに追い出さないようにする
        for (k, _) in frame.batches.iter().flat_map(levels) {
            if let Some(m) = self.models.get_mut(k) {
                m.used = self.frame;
            }
        }
        let mut ready = vec![false; frame.batches.len()];
        for (i, b) in frame.batches.iter().enumerate() {
            ready[i] = true;
            for (key, model) in levels(b) {
                match self.upload(key, model) {
                    Ok(()) => {
                        self.models.get_mut(key).expect("uploaded").used = self.frame;
                        if let Err(e) = self.upload_textures(w, key, model) {
                            problems.push(format!("「{}」: {e}", b.name));
                        }
                    }
                    Err(e) => {
                        ready[i] = false;
                        problems.push(format!("「{}」: {e}", b.name));
                    }
                }
            }
        }
        let Some(size) = self.targets.as_ref().map(|t| t.size) else { return problems };
        w.resize(&self.device, size);
        w.set_air(&self.device, &self.queue, &frame.atmosphere);
        self.load_instances(w, frame);

        // ---- 視点と影の範囲 ----
        let eye = Eye::of(&scene.view, size);
        let sun_dir = Vec3::from(frame.atmosphere.sun.direction).normalize_or(Vec3::Y);
        let all = w.spheres.iter().fold(None, |a, s| {
            let (c, r) = (s.truncate(), Vec3::splat(s.w));
            Some(Bounds::union(a, Bounds { min: (c - r).to_array(), max: (c + r).to_array() }))
        });
        let far = all.map_or(10.0, |b| b.corners().iter().map(|c| (*c - eye.at).dot(eye.forward)).fold(5.0f32, f32::max)).min(6000.0);
        let (side, mirror) = match scene.quality {
            Quality::Draft => (1024, 128),
            Quality::Standard => (2048, 256),
            Quality::High => (4096, 256),
        };
        if w.shadow_map.0 != side {
            w.shadow_map = shadow_map(&self.device, side);
        }
        let shadows = sun_dir.y > -0.02 && frame.atmosphere.sun.irradiance.iter().any(|v| *v > 1.0e-6);
        self.stats = Stats { geometry_bytes: self.bytes(), instances: frame.instances as u32, ..Default::default() };
        self.update_lamps(w, frame, &ready, side / 8);
        self.send_lights(w, frame);

        // ---- 空の見え方 ----
        let use_ao = scene.quality != Quality::Draft;
        if use_ao {
            self.update_open(w, frame, &ready, &eye);
        }
        // ---- 近くの写し ----
        let slots = self.update_near(w, frame, &ready, &eye, (sun_dir, shadows), mirror);

        // ---- 描くものを選んで、値を送る ----
        let casts = cascades(eye.at, eye.forward, eye.tan, far, sun_dir, side);
        let picked = self.pick(w, frame, &ready, &Choice { eye: &eye, casts: &casts, what: What::View, shadows, hidden: None, slots });
        self.stats.visible = picked.seen;
        self.send_draws(w, &picked.visible, &picked.materials);
        self.send_frame(w, frame, &eye, &casts, use_ao, true);
        let slices = if scene.quality == Quality::High { [1.2f32, 4.0, 8.0, 0.0] } else { [1.2, 2.0, 6.0, 0.0] };
        self.queue.write_buffer(&w.ao_params, 0, bytemuck::cast_slice(&slices));

        if linear && w.sized.as_ref().is_some_and(|s| s.linear.is_none()) {
            let t = texture(&self.device, size, LINEAR, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, &[]);
            w.sized.as_mut().expect("sized").linear = Some(t);
        }
        let s = w.sized.as_ref().expect("sized");
        let near = w.near.as_ref().map_or(&w.near_tools.none, |n| &n.all);
        let ao = if use_ao { &s.ao } else { &w.no_ao };
        let opened = if use_ao && w.open.is_some() { &s.open } else { &w.no_ao };
        let light_bind = self.light_bind(w, ao, opened, near, &w.air.as_ref().expect("set").background);
        let frame_bind = w.frame_bind.as_ref().expect("bound");

        // ---- 描く ----
        let mut enc = self.device.create_command_encoder(&Default::default());
        let stamp = |begin, end| stamps(w, begin, end);
        let mut submitted = 0u64;
        let shot = Shot { w, frame, picked: &picked };
        submitted += self.draw_shadows(shot, &mut enc, stamp(Some(0), None));
        if use_ao {
            submitted += self.draw_places(shot, &mut enc, [&s.gbuffer, &s.gbuffer_depth]);
            if let Some(o) = w.open.as_ref() {
                let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &w.open_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&s.gbuffer) },
                        wgpu::BindGroupEntry { binding: 1, resource: w.open_data.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&o.all) },
                        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&w.shadow_sampler) },
                        wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&o.ground_all) },
                        wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&o.place_all) },
                        wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&w.clamp) },
                    ],
                });
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("open"),
                    color_attachments: &[color_to(&s.open, None)],
                    ..Default::default()
                });
                pass.set_pipeline(&w.open_pass);
                pass.set_bind_group(0, frame_bind, &[]);
                pass.set_bind_group(1, &bind, &[]);
                pass.draw(0..3, 0..1);
            }
            for (to, bind, pipeline) in [(&s.raw, &s.ao_bind, &w.ao), (&s.ao, &s.blur_bind, &w.blur)] {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("ao"),
                    color_attachments: &[color_to(to, None)],
                    ..Default::default()
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, frame_bind, &[]);
                pass.set_bind_group(1, bind, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        submitted += self.draw_colors(shot, &mut enc, [&s.hdr, &s.depth], None, &light_bind);
        let out = self.targets.as_ref().expect("sized").resolve.clone();
        let extra = linear.then(|| view(s.linear.as_ref().expect("made")));
        let mut finals = vec![(&out, &w.tone)];
        finals.extend(extra.as_ref().map(|v| (v, &w.linear)));
        for (i, (to, pipeline)) in finals.iter().enumerate() {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("tone"),
                color_attachments: &[color_to(to, None)],
                timestamp_writes: stamp(None, (i == 0).then_some(1)),
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, frame_bind, &[]);
            pass.set_bind_group(1, &s.tone_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        if let Some((q, resolve, read)) = &w.timer {
            enc.resolve_query_set(q, 0..2, resolve, 0);
            enc.copy_buffer_to_buffer(resolve, 0, read, 0, 16);
        }
        self.queue.submit([enc.finish()]);
        let drawn = picked.main.iter().chain(&picked.glass);
        self.stats.triangles = drawn
            .clone()
            .map(|d| u64::from(self.models[level_key(&frame.batches[d.key], d.level)].parts[d.part].count / 3) * u64::from(d.to - d.from))
            .sum();
        self.stats.draws += drawn.count() as u32
            + picked.shadow.iter().map(|s| s.len() as u32).sum::<u32>()
            + if use_ao { picked.main.len() as u32 } else { 0 };
        self.stats.submitted += submitted;
        problems
    }

    /// 映り込みを持つ物を選び、足りない写しと古い写しを撮る。返すのは、置いた物の番号 → 写しの番号 + 1。
    fn update_near(
        &mut self,
        w: &mut World,
        frame: &Frame,
        ready: &[bool],
        eye: &Eye,
        light: (Vec3, bool),
        side: u32,
    ) -> HashMap<u32, u32> {
        let mut found = Vec::new();
        let planes = eye.planes();
        let mut first = 0u32;
        for (bi, b) in frame.batches.iter().enumerate() {
            let start = first;
            first += b.worlds.len() as u32;
            if !ready[bi] || !self.models[&b.key].parts.iter().any(|p| glossy(material_of(b, &p.material), p.textures.as_ref())) {
                continue;
            }
            for (k, owner) in b.owners.iter().enumerate() {
                let instance = start + k as u32;
                let s = w.spheres[instance as usize];
                if s.w <= near::LARGE {
                    let to = s.truncate() - eye.at;
                    let seen = in_view(eye.at, &planes, s) && to.dot(eye.forward) > -s.w;
                    let pixels = s.w / (to.length().max(eye.near) * eye.pixel());
                    found.push(near::Candidate { who: format!("{owner}/{k}"), instance, center: s.truncate(), seen, pixels });
                }
            }
        }
        // 選ぶときは向きを見ない。向きで入れ替わると、窓の 6 面の境目がずれる
        let mut chosen = near::choose(found);
        chosen.retain(|c| c.0.seen);
        let mut slots = HashMap::new();
        let mut probes = [[0f32; 4]; near::SLOTS];
        if !chosen.is_empty() {
            if w.near.as_ref().is_none_or(|n| n.side != side) {
                w.near = Some(near::Near::new(&self.device, &w.near_tools, &w.env_sampler, side));
            }
            let mut n = w.near.take().expect("made");
            // 前と同じ物には同じ場所を使い、残りは長く使っていない場所へ入れる
            let at: Vec<Option<usize>> = chosen.iter().map(|(c, _)| n.slots.iter().position(|s| s.who == c.who)).collect();
            for i in at.iter().flatten() {
                n.slots[*i].used = self.frame;
            }
            let made = {
                let mut h = DefaultHasher::new();
                (w.content, ready, w.shadow_map.0, &frame.atmosphere.key, format!("{:?}{:?}", frame.haze, frame.lights)).hash(&mut h);
                h.finish().max(1)
            };
            let mut stale = Vec::new();
            for ((c, weight), at) in chosen.iter().zip(at) {
                let i = at.unwrap_or_else(|| {
                    let i = (0..near::SLOTS).min_by_key(|i| n.slots[*i].used).expect("slots");
                    n.slots[i] = near::Slot { who: c.who.clone(), used: self.frame, ..Default::default() };
                    i
                });
                if n.slots[i].made != made {
                    stale.push((n.slots[i].at, i, c));
                }
                slots.insert(c.instance, i as u32 + 1);
                probes[i][3] = *weight;
            }
            // 撮ったことのない物、古い物の順
            stale.sort_by_key(|s| s.0);
            for (_, i, c) in stale.iter().take(self.reflections_per_frame) {
                self.shoot_near(w, &n, frame, ready, (*i, c), light);
                n.slots[*i] = near::Slot { who: c.who.clone(), made, center: c.center, used: self.frame, at: self.frame };
                self.stats.reflections_made += 1;
            }
            self.stats.reflections = chosen.len() as u32;
            self.stats.reflections_waiting = stale.len() as u32 - self.stats.reflections_made;
            for (p, s) in probes.iter_mut().zip(&n.slots) {
                // まだ 1 度も撮っていなければ、空の反射のまま
                *p = s.center.extend(if s.at == 0 { 0.0 } else { p[3] }).to_array();
            }
            w.near = Some(n);
        }
        self.stats.reflection_bytes = w.near.as_ref().map_or(0, |n| n.bytes);
        self.queue.write_buffer(&w.probes, 0, bytemuck::cast_slice(&probes));
        slots
    }

    /// 空の見え方の地図のうち、足りないものと古いものを撮る (契約 §18)。
    fn update_open(&mut self, w: &mut World, frame: &Frame, ready: &[bool], eye: &Eye) {
        let mut o = w.open.take().unwrap_or_else(|| open::Open::new(&self.device));
        let dirs = open::directions();
        let air = &frame.atmosphere;
        // 向き 1 つ分の広さ (約 25 度) にならした空
        let env = &air.lighting.specular[2];
        for (i, d) in dirs.iter().enumerate() {
            o.data.dirs[i] = d.extend(0.0).to_array();
            o.data.sky[i] = env.sample(*d).extend(0.0).to_array();
        }
        let sign = |v: &dyn Fn(&mut DefaultHasher)| {
            let mut h = DefaultHasher::new();
            (w.content, ready).hash(&mut h);
            v(&mut h);
            h.finish().max(1)
        };
        let whole = |c: Vec3| c.to_array().map(f32::to_bits);
        let reach = |unit: usize| match unit.checked_sub(open::GROUND.len()) {
            None => open::GROUND[unit],
            Some(k) => open::REACH[k * open::BATCH / open::DIRS],
        };
        let mut stale: Vec<(usize, u64)> = Vec::new();
        for (unit, made) in o.made.iter().enumerate() {
            let center = whole(open::center(eye.at, reach(unit)));
            let now = sign(&|h| {
                center.hash(h);
                if unit < open::GROUND.len() {
                    (w.shadow_map.0, &air.key, format!("{:?}", frame.lights)).hash(h);
                }
            });
            if *made != now {
                stale.push((unit, now));
            }
        }
        // 撮ったことのないもの、次に、長く待っているものから
        stale.sort_by_key(|(u, _)| (o.made[*u] != 0, (*u + open::UNITS - o.next) % open::UNITS));
        let budget = if self.reflections_per_frame == usize::MAX { usize::MAX } else { open::UNITS_PER_FRAME };
        let now: Vec<_> = stale.iter().take(budget).copied().collect();
        for (n, (unit, sign)) in now.iter().enumerate() {
            let center = open::center(eye.at, reach(*unit));
            let mut enc = self.device.create_command_encoder(&Default::default());
            let time = [(n == 0).then_some(4), (n + 1 == now.len()).then_some(5)];
            if *unit < open::GROUND.len() {
                self.shoot_ground(w, &mut o, &mut enc, frame, ready, (*unit, center), time);
            } else {
                self.shoot_sky(w, &mut o, &mut enc, frame, ready, (*unit - open::GROUND.len(), center, reach(*unit)), time);
            }
            if let (Some((q, resolve, read)), Some(_)) = (&w.timer, time[1]) {
                enc.resolve_query_set(q, 4..6, resolve, wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT * 2);
                enc.copy_buffer_to_buffer(resolve, wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT * 2, read, 32, 16);
            }
            self.queue.submit([enc.finish()]);
            o.made[*unit] = *sign;
            o.next = (*unit + 1) % open::UNITS;
        }
        self.queue.write_buffer(&w.open_data, 0, bytemuck::bytes_of(&o.data));
        self.stats.open_made = now.len() as u32;
        self.stats.open_waiting = (stale.len() - now.len()) as u32;
        self.stats.open_bytes = o.bytes;
        w.open = Some(o);
    }

    /// 空の 4 つの向きから、影の地図を撮る。
    #[expect(clippy::too_many_arguments)]
    fn shoot_sky(
        &mut self,
        w: &mut World,
        o: &mut open::Open,
        enc: &mut wgpu::CommandEncoder,
        frame: &Frame,
        ready: &[bool],
        (unit, center, reach): (usize, Vec3, f32),
        [begin, end]: [Option<u32>; 2],
    ) {
        let (dirs, first) = (open::directions(), unit * open::BATCH);
        let casts: [Cascade; CASCADES] =
            std::array::from_fn(|k| cast(center, reach, [0.0, 1.0], dirs[(first + k) % open::DIRS], open::SIDE));
        let eye = Eye::face(center, near::FACES[0], open::SIDE);
        // 近くの段だけ、元の形で撮る
        let what = What::Maps { coarse: reach > open::REACH[0] };
        let picked =
            self.pick(w, frame, ready, &Choice { eye: &eye, casts: &casts, what, shadows: true, hidden: None, slots: HashMap::new() });
        self.send_draws(w, &picked.visible, &picked.materials);
        self.send_frame(w, frame, &eye, &casts, false, false);
        for (k, list) in picked.shadow.iter().enumerate() {
            o.data.matrices[first + k] = casts[k].matrix.to_cols_array_2d();
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("open"),
                depth_stencil_attachment: depth_to(&o.layers[first + k], 1.0, wgpu::StoreOp::Store),
                timestamp_writes: stamps(w, begin.filter(|_| k == 0), end.filter(|_| k + 1 == CASCADES)),
                ..Default::default()
            });
            pass.set_bind_group(0, w.frame_bind.as_ref().expect("bound"), &[]);
            pass.set_bind_group(2, &w.cascade_bind, &[k as u32 * w.cascade_stride]);
            self.stats.submitted +=
                self.run(Shot { w, frame, picked: &picked }, &mut pass, list, [&w.open_shadow, &w.open_shadow_mask, &w.open_shadow]);
        }
    }

    /// 照らされた地面を、真上から撮る。明るさと、中心からの深さ。
    #[expect(clippy::too_many_arguments)]
    fn shoot_ground(
        &mut self,
        w: &mut World,
        o: &mut open::Open,
        enc: &mut wgpu::CommandEncoder,
        frame: &Frame,
        ready: &[bool],
        (unit, center): (usize, Vec3),
        [begin, end]: [Option<u32>; 2],
    ) {
        let r = open::GROUND[unit];
        let sun = Vec3::from(frame.atmosphere.sun.direction).normalize_or(Vec3::Y);
        // 影は 1 段で全体を覆い、残りの段には何も入れない
        let casts: [Cascade; CASCADES] =
            std::array::from_fn(|k| cast(center, if k == 0 { r * 1.5 } else { 1.0e-3 }, [0.0, 1.0e9], sun, w.shadow_map.0));
        // 真上から見た地面か、太陽から見た物か
        let from_sun = unit == open::FROM_SUN;
        let towards = if from_sun { sun } else { Vec3::Y };
        let right = if from_sun { casts[0].axes[0] } else { Vec3::X };
        let up = towards.cross(right);
        let mut eye = Eye {
            at: center,
            right,
            up,
            forward: -towards,
            tan: [1.0; 2],
            near: 0.05,
            size: [open::SIDE; 2],
            exposure_ev: 0.0,
            flat: Some([r, 0.0]),
        };
        let choice = Choice {
            eye: &eye,
            casts: &casts,
            what: if from_sun { What::Objects } else { What::Ground },
            shadows: true,
            hidden: None,
            slots: HashMap::new(),
        };
        let picked = self.pick(w, frame, ready, &choice);
        self.send_draws(w, &picked.visible, &picked.materials);
        // 高さは中心から測る。半精度なので、遠くから測ると粗くなる
        self.send_frame(w, frame, &eye, &casts, false, false);
        let mut first = self.device.create_command_encoder(&Default::default());
        let mut count = self.draw_places(Shot { w, frame, picked: &picked }, &mut first, [&o.place[unit], &o.flat_depth]);
        self.queue.submit([first.finish()]);
        // 明るさは、どこも真上から見たものにする。中心から見ると、近くの路面が真横から照って見える
        eye.at += towards * 1.0e4;
        eye.flat = Some([r, 1.0e4]);
        self.send_frame(w, frame, &eye, &casts, false, false);
        o.data.ground[unit] = center.extend(r).to_array();
        let sky = &w.air.as_ref().expect("set").env;
        let bind = self.light_bind(w, &w.no_ao, &w.no_ao, &w.near_tools.none, sky);
        let frame_bind = w.frame_bind.as_ref().expect("bound");
        let shot = Shot { w, frame, picked: &picked };
        count += self.draw_shadows(shot, enc, stamps(w, begin, None));
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ground"),
                color_attachments: &[color_to(&o.hdr, Some(&o.ground[unit][0]))],
                depth_stencil_attachment: depth_to(&o.depth, 0.0, wgpu::StoreOp::Discard),
                ..Default::default()
            });
            pass.set_bind_group(0, frame_bind, &[]);
            pass.set_bind_group(2, &bind, &[]);
            count += self.run(shot, &mut pass, &picked.main, [&w.opaque, &w.mask, &w.blend]);
        }
        let levels = &o.ground[unit];
        for l in 1..levels.len() {
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &w.shrink_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&levels[l - 1]) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&w.clamp) },
                ],
            });
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shrink"),
                color_attachments: &[color_to(&levels[l], None)],
                timestamp_writes: stamps(w, None, end.filter(|_| l + 1 == levels.len())),
                ..Default::default()
            });
            pass.set_pipeline(&w.shrink);
            pass.set_bind_group(0, frame_bind, &[]);
            pass.set_bind_group(1, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.stats.submitted += count;
    }

    /// 物の中心から 6 面を描き、写しにする。
    fn shoot_near(
        &mut self,
        w: &mut World,
        n: &near::Near,
        frame: &Frame,
        ready: &[bool],
        (slot, c): (usize, &near::Candidate),
        (sun, shadows): (Vec3, bool),
    ) {
        // 背景に見えるだけの画像は、映り込みにも入れない (契約 §11)
        let a = &frame.atmosphere;
        let air = w.air.as_ref().expect("set");
        let sky = &if Arc::ptr_eq(&a.background, &a.light_source) { air.background.clone() } else { air.env.clone() };
        let casts = cascades_around(c.center, 800.0, sun, w.shadow_map.0);
        let mut submitted = 0;
        for (face, look) in near::FACES.into_iter().enumerate() {
            let eye = Eye::face(c.center, look, n.side);
            // 影は 6 面で同じなので、最初の 1 回だけ描く
            let choice = Choice {
                eye: &eye,
                casts: &casts,
                what: What::View,
                shadows: shadows && face == 0,
                hidden: Some(c.instance),
                slots: HashMap::new(),
            };
            let picked = self.pick(w, frame, ready, &choice);
            self.send_draws(w, &picked.visible, &picked.materials);
            self.send_frame(w, frame, &eye, &casts, false, false);
            let bind = self.light_bind(w, &w.no_ao, &w.no_ao, &w.near_tools.none, sky);
            let frame_bind = w.frame_bind.as_ref().expect("bound");
            let mut enc = self.device.create_command_encoder(&Default::default());
            let shot = Shot { w, frame, picked: &picked };
            if face == 0 {
                let begin = (self.stats.reflections_made == 0).then_some(2);
                submitted += self.draw_shadows(shot, &mut enc, stamps(w, begin, None));
            }
            submitted += self.draw_places(shot, &mut enc, [&n.place, &n.place_depth]);
            submitted += self.draw_colors(shot, &mut enc, [&n.hdr, &n.depth], Some(&n.color), &bind);
            n.take(&mut enc, &w.near_tools, frame_bind, slot, face);
            if face == 5 {
                n.blur(&mut enc, &w.near_tools, frame_bind, slot);
                // 終わりの時刻だけを取るための、何も描かないパス
                drop(enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("near end"),
                    color_attachments: &[color_to(&n.color, None)],
                    timestamp_writes: stamps(w, None, Some(3)),
                    ..Default::default()
                }));
                if let Some((q, resolve, read)) = &w.timer {
                    enc.resolve_query_set(q, 2..4, resolve, wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT);
                    enc.copy_buffer_to_buffer(resolve, wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT, read, 16, 16);
                }
            }
            self.queue.submit([enc.finish()]);
            self.stats.draws +=
                picked.main.len() as u32 * 2 + picked.glass.len() as u32 + picked.shadow.iter().map(|s| s.len() as u32).sum::<u32>();
        }
        self.stats.submitted += submitted;
    }

    /// 描くものを選ぶ。
    fn pick(&self, w: &World, frame: &Frame, ready: &[bool], c: &Choice) -> Picked {
        let Choice { eye, casts, shadows, hidden, slots, what } = c;
        let (planes, pixel) = (eye.planes(), eye.pixel());
        let mut out = Picked::default();
        let mut glass: Vec<(f32, Draw)> = Vec::new();
        let mut first = 0u32;
        for (bi, b) in frame.batches.iter().enumerate() {
            let range = first..first + b.worlds.len() as u32;
            first = range.end;
            if !ready[bi] {
                continue;
            }
            for (level, (key, _)) in levels(b).enumerate() {
                let simple = b.far.is_some();
                // 画面での半径が小さい物は、粗い形に替える
                let coarse = |i: u32| {
                    let s = w.spheres[i as usize];
                    let d = (s.truncate() - eye.at).dot(eye.forward).max(eye.near);
                    s.w < d * pixel * FAR_PIXELS
                };
                let g = &self.models[key];
                let start = out.materials.len() as u32;
                let resolved: Vec<&Material> = g.parts.iter().map(|p| material_of(b, &p.material)).collect();
                out.materials.extend(g.parts.iter().zip(&resolved).map(|(p, m)| material_data(m, p.textures.as_ref())));
                // 鏡像の配置では面の表裏が入れ替わるので、分けて描く
                for mirrored in [false, true] {
                    let mine = |i: &u32| (b.worlds[(*i - range.start) as usize].determinant() < 0.0) == mirrored;
                    // 上の 8 ビットに、使う写しの番号を入れる
                    let mark = |i: u32| i | slots.get(&i).copied().unwrap_or(0) << 24;
                    let visible = &mut out.visible;
                    let mut push = |list: &mut Vec<Draw>, see: &dyn Fn(u32) -> bool| -> (u32, u32) {
                        let from = visible.len() as u32;
                        visible.extend(range.clone().filter(mine).filter(|i| see(*i)).map(mark));
                        let to = visible.len() as u32;
                        if to > from {
                            for (part, m) in resolved.iter().enumerate() {
                                if m.world_alpha_mode() == AlphaMode::Blend {
                                    continue;
                                }
                                let pipeline = if m.double_sided { 2 } else { usize::from(mirrored) };
                                list.push(Draw {
                                    key: bi,
                                    level,
                                    part,
                                    material: start + part as u32,
                                    pipeline,
                                    alpha: m.world_alpha_mode(),
                                    from,
                                    to,
                                });
                            }
                        }
                        (from, to)
                    };
                    let seen = |i: u32| {
                        if *what == What::Lamp {
                            return level == 0 && in_view(eye.at, &planes, w.spheres[i as usize]);
                        }
                        if matches!(what, What::Ground | What::Objects) {
                            let s = w.spheres[i as usize];
                            let d = s.truncate() - eye.at;
                            let r = eye.flat.map_or(0.0, |f| f[0]) + s.w;
                            let ground = b.owners.iter().all(String::is_empty)
                                || (s.w > near::LARGE && is_floor(g.bounds, b.worlds[(i - range.start) as usize]));
                            let inside = d.dot(eye.right).abs() < r && d.dot(eye.up).abs() < r;
                            return if *what == What::Ground { ground } else { !ground && inside && (level == 1) == simple };
                        }
                        if matches!(what, What::Maps { .. }) || *hidden == Some(i) || (simple && coarse(i) != (level == 1)) {
                            return false;
                        }
                        let s = w.spheres[i as usize];
                        let d = (s.truncate() - eye.at).dot(eye.forward);
                        // 1 画素の半分に満たない物は飛ばす
                        in_view(eye.at, &planes, s) && (d < s.w || s.w > d * pixel * 0.25)
                    };
                    let (from, to) = push(&mut out.main, &seen);
                    out.seen += to - from;
                    if *shadows {
                        for (k, c) in casts.iter().enumerate() {
                            let far = match what {
                                What::Maps { coarse } => *coarse,
                                _ => k >= 2,
                            };
                            if simple && far != (level == 1) {
                                continue;
                            }
                            push(&mut out.shadow[k], &|i| {
                                let s = w.spheres[i as usize];
                                // 写しの影は 6 面で使い回すので、向きでは省かない
                                c.sees(s) && (*what != What::View || hidden.is_some() || can_shade(eye.at, eye.forward, &planes, c, s))
                            });
                        }
                    }
                    if *what != What::Lamp && resolved.iter().any(|m| m.world_alpha_mode() == AlphaMode::Blend) {
                        // 半透明は 1 つずつ、奥から描く
                        for i in range.clone().filter(|i| mine(i) && seen(*i)) {
                            let d = (w.spheres[i as usize].truncate() - eye.at).length();
                            let from = out.visible.len() as u32;
                            out.visible.push(mark(i));
                            glass.extend(resolved.iter().enumerate().filter(|(_, m)| m.world_alpha_mode() == AlphaMode::Blend).map(
                                |(part, m)| {
                                    let pipeline = if m.double_sided { 2 } else { usize::from(mirrored) };
                                    let material = start + part as u32;
                                    (d, Draw { key: bi, level, part, material, pipeline, alpha: m.world_alpha_mode(), from, to: from + 1 })
                                },
                            ));
                        }
                    }
                }
            }
        }
        glass.sort_by(|a, b| b.0.total_cmp(&a.0));
        out.glass = glass.into_iter().map(|g| g.1).collect();
        out
    }

    /// 見る所と光の値を送る。`disc` は太陽の円盤を描くか。
    fn send_frame(&self, w: &World, frame: &Frame, eye: &Eye, casts: &[Cascade; CASCADES], use_ao: bool, disc: bool) {
        let a = &frame.atmosphere;
        let steps = w.air.as_ref().expect("set").steps;
        let sun = a.sun.irradiance;
        let disc = disc && Arc::ptr_eq(&a.background, &a.light_source) && a.background.width <= 512;
        let sun_dir = Vec3::from(a.sun.direction).normalize_or(Vec3::Y);
        let flag = |v: bool| f32::from(u8::from(v));
        let data = FrameData {
            view_proj: eye.view_proj().to_cols_array_2d(),
            cascades: std::array::from_fn(|k| casts[k].matrix.to_cols_array_2d()),
            splits: std::array::from_fn(|k| [casts[k].end, casts[k].texel, 0.0, 0.0]),
            eye: eye.at.extend(1.0).to_array(),
            right: eye.right.extend(eye.tan[0]).to_array(),
            up: eye.up.extend(eye.tan[1]).to_array(),
            forward: eye.forward.extend(eye.near).to_array(),
            sun_dir: sun_dir.extend(flag(disc)).to_array(),
            sun: [sun[0], sun[1], sun[2], 2f32.powf(eye.exposure_ev)],
            sh: a.lighting.sh.map(|c| [c[0], c[1], c[2], 0.0]),
            // 平らに写すときの目は遠くにあるので、間の霞を入れない
            haze: frame
                .haze
                .filter(|_| eye.flat.is_none())
                .map_or([0.0, 1.0, 0.0, (steps - 1) as f32], |h| [3.912 / (h.visibility_km * 1000.0), h.height_m, 1.0, (steps - 1) as f32]),
            size: [eye.size[0] as f32, eye.size[1] as f32, flag(use_ao), frame.lights.len().min(64) as f32],
        };
        self.queue.write_buffer(&w.frame, 0, bytemuck::bytes_of(&data));
    }

    fn send_lights(&self, w: &World, frame: &Frame) {
        let mut lights = [LightData::zeroed(); 64];
        for ((o, l), slot) in lights.iter_mut().zip(&frame.lights).zip(lamps::slots(frame)) {
            // 全方向へ一様に出したときの放射強度。kW に直す
            let k = l.power_w / 1000.0 / (4.0 * std::f32::consts::PI);
            let dir = Vec3::from(l.direction).normalize_or(Vec3::NEG_Y);
            *o = LightData {
                place: [l.location[0], l.location[1], l.location[2], slot.map_or(0.0, |i| (i + 1) as f32)],
                color: [l.color[0] * k, l.color[1] * k, l.color[2] * k, if l.kind == LightKind::Spot { 1.0 } else { 0.0 }],
                dir: dir.extend((l.cone_deg.to_radians() * 0.5).cos()).to_array(),
            };
        }
        self.queue.write_buffer(&w.lights, 0, bytemuck::cast_slice(&lights));
    }

    fn light_bind(
        &self,
        w: &World,
        ao: &wgpu::TextureView,
        open: &wgpu::TextureView,
        near: &wgpu::TextureView,
        sky: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let air = w.air.as_ref().expect("set");
        let tex = |binding, v| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) };
        let smp = |binding, v| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::Sampler(v) };
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &w.light_layout,
            entries: &[
                tex(0, &w.shadow_map.1),
                smp(1, &w.shadow_sampler),
                tex(2, &air.env),
                tex(3, sky),
                smp(4, &w.env_sampler),
                tex(5, &w.brdf),
                smp(6, &w.clamp),
                wgpu::BindGroupEntry { binding: 7, resource: w.lights.as_entire_binding() },
                tex(8, ao),
                wgpu::BindGroupEntry { binding: 9, resource: w.probes.as_entire_binding() },
                tex(10, near),
                tex(11, open),
                tex(12, &w.lamps.cubes),
            ],
        })
    }

    fn draw_shadows(&self, shot: Shot, enc: &mut wgpu::CommandEncoder, mut first: Option<wgpu::RenderPassTimestampWrites>) -> u64 {
        let w = shot.w;
        let mut count = 0;
        for (k, list) in shot.picked.shadow.iter().enumerate() {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cascade"),
                depth_stencil_attachment: depth_to(&w.shadow_map.2[k], 1.0, wgpu::StoreOp::Store),
                timestamp_writes: first.take(),
                ..Default::default()
            });
            pass.set_bind_group(0, w.frame_bind.as_ref().expect("bound"), &[]);
            pass.set_bind_group(2, &w.cascade_bind, &[k as u32 * w.cascade_stride]);
            count += self.run(shot, &mut pass, list, [&w.shadow, &w.shadow_mask, &w.shadow]);
        }
        count
    }

    /// 法線と奥行き。
    fn draw_places(&self, shot: Shot, enc: &mut wgpu::CommandEncoder, [to, depth]: [&wgpu::TextureView; 2]) -> u64 {
        let w = shot.w;
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("depth"),
            color_attachments: &[color_to(to, None)],
            depth_stencil_attachment: depth_to(depth, 0.0, wgpu::StoreOp::Discard),
            ..Default::default()
        });
        pass.set_bind_group(0, w.frame_bind.as_ref().expect("bound"), &[]);
        pass.set_bind_group(2, &w.none_bind, &[]);
        self.run(shot, &mut pass, &shot.picked.main, [&w.depth; 3])
    }

    /// 色。物、空、半透明の順。`resolve` があれば、4 標本の平均も残す。
    fn draw_colors(
        &self,
        shot: Shot,
        enc: &mut wgpu::CommandEncoder,
        [to, depth]: [&wgpu::TextureView; 2],
        resolve: Option<&wgpu::TextureView>,
        lights: &wgpu::BindGroup,
    ) -> u64 {
        let w = shot.w;
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("world"),
            color_attachments: &[color_to(to, resolve)],
            depth_stencil_attachment: depth_to(depth, 0.0, wgpu::StoreOp::Discard),
            ..Default::default()
        });
        pass.set_bind_group(0, w.frame_bind.as_ref().expect("bound"), &[]);
        pass.set_bind_group(2, lights, &[]);
        let sets = [&w.opaque, &w.mask, &w.blend];
        let solid = self.run(shot, &mut pass, &shot.picked.main, sets);
        pass.set_pipeline(&w.sky);
        pass.set_bind_group(1, &w.none_bind, &[]);
        pass.set_bind_group(2, lights, &[]);
        pass.draw(0..3, 0..1);
        solid + self.run(shot, &mut pass, &shot.picked.glass, sets)
    }

    /// 命令を並べる。描いた三角形の数を返す。
    fn run(&self, Shot { w, frame, .. }: Shot, pass: &mut wgpu::RenderPass, list: &[Draw], [plain, mask, blend]: [&Set; 3]) -> u64 {
        let mut count = 0;
        for d in list {
            let p = &self.models[level_key(&frame.batches[d.key], d.level)].parts[d.part];
            let set = match d.alpha {
                AlphaMode::Opaque => plain,
                AlphaMode::Mask => mask,
                AlphaMode::Blend => blend,
            };
            pass.set_pipeline(&set[d.pipeline]);
            pass.set_bind_group(1, &p.textures.as_ref().expect("made").bind, &[]);
            pass.set_bind_group(3, &w.materials.1, &[(u64::from(d.material) * w.material_stride) as u32]);
            pass.set_vertex_buffer(0, p.vertices.slice(..));
            pass.set_vertex_buffer(1, p.uvs.slice(..));
            pass.set_index_buffer(p.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..p.count, 0, d.from..d.to);
            count += u64::from(p.count / 3) * u64::from(d.to - d.from);
        }
        count
    }

    /// 配置の行列を送る。同じ配置なら送り直さない。
    fn load_instances(&mut self, w: &mut World, frame: &Frame) {
        if w.loaded == frame.id && w.frame_bind.is_some() {
            return;
        }
        let mut data = Vec::with_capacity(frame.instances);
        w.spheres.clear();
        for b in &frame.batches {
            let base = self.models.get(&b.key).and_then(|m| m.bounds);
            for m in &b.worlds {
                let n = Mat3::from_mat4(*m).inverse().transpose();
                data.push(Instance {
                    world: m.to_cols_array_2d(),
                    normal: [n.x_axis, n.y_axis, n.z_axis].map(|v| v.extend(0.0).to_array()),
                });
                let scale = m.x_axis.length().max(m.y_axis.length()).max(m.z_axis.length());
                w.spheres.push(base.map_or(Vec4::ZERO, |b| m.transform_point3(b.center()).extend(b.radius() * scale)));
            }
        }
        let mut h = DefaultHasher::new();
        bytemuck::cast_slice::<_, u8>(&data).hash(&mut h);
        frame.batches.iter().for_each(|b| (&b.key, b.worlds.len(), format!("{:?}", b.materials)).hash(&mut h));
        w.content = h.finish();
        if data.is_empty() {
            data.push(Instance::zeroed());
        }
        if data.len() as u64 > w.instances.1 {
            let n = (data.len() as u64).next_power_of_two();
            w.instances = (self.storage(n * size_of::<Instance>() as u64), n);
            w.frame_bind = None;
        }
        self.queue.write_buffer(&w.instances.0, 0, bytemuck::cast_slice(&data));
        // 載らなかったモデルがあれば外形が分からないので、次の描画で作り直す
        w.loaded = if frame.batches.iter().all(|b| self.models.contains_key(&b.key)) { frame.id } else { 0 };
    }

    fn storage(&self, size: u64) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn send_draws(&mut self, w: &mut World, visible: &[u32], materials: &[MaterialData]) {
        if visible.len() as u64 > w.visible.1 {
            let n = (visible.len() as u64).next_power_of_two();
            w.visible = (self.storage(n * 4), n);
            w.frame_bind = None;
        }
        if !visible.is_empty() {
            self.queue.write_buffer(&w.visible.0, 0, bytemuck::cast_slice(visible));
        }
        if materials.len() as u64 > w.materials.2 {
            w.materials =
                material_buffer(&self.device, &w.material_layout, w.material_stride, (materials.len() as u64).next_power_of_two());
        }
        if !materials.is_empty() {
            let mut raw = vec![0u8; materials.len() * w.material_stride as usize];
            for (m, o) in materials.iter().zip(raw.chunks_mut(w.material_stride as usize)) {
                o[..size_of::<MaterialData>()].copy_from_slice(bytemuck::bytes_of(m));
            }
            self.queue.write_buffer(&w.materials.0, 0, &raw);
        }
        if w.frame_bind.is_none() {
            w.frame_bind = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &w.frame_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: w.frame.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: w.instances.0.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: w.visible.0.as_entire_binding() },
                ],
            }));
        }
    }

    /// 映り込みの写しと空の見え方を、次の描画で全部撮り直す (計測用)。
    pub(crate) fn forget_reflections(&mut self) {
        if let Some(n) = self.world.as_mut().and_then(|w| w.near.as_mut()) {
            n.slots.iter_mut().for_each(|s| s.made = 0);
        }
        if let Some(o) = self.world.as_mut().and_then(|w| w.open.as_mut()) {
            o.made = [0; open::UNITS];
        }
    }

    /// 直前の世界の描画に GPU が使った時間 (ms)。測れない装置では None。
    /// [画面, 写しの撮り直し, 空の見え方の撮り直し]
    pub(crate) fn world_gpu_ms(&self) -> Option<[f64; 3]> {
        let (_, _, read) = self.world.as_ref()?.timer.as_ref()?;
        read.map_async(wgpu::MapMode::Read, .., |_| {});
        self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(20)) }).ok()?;
        let t: [u64; 6] = {
            let data = read.get_mapped_range(..).ok()?;
            bytemuck::pod_read_unaligned(&data[..48])
        };
        read.unmap();
        let ms = |a: u64, b: u64| b.saturating_sub(a) as f64 * f64::from(self.queue.get_timestamp_period()) / 1.0e6;
        Some([
            ms(t[0], t[1]),
            if self.stats.reflections_made > 0 { ms(t[2], t[3]) } else { 0.0 },
            if self.stats.open_made > 0 { ms(t[4], t[5]) } else { 0.0 },
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_floats_match_known_values() {
        for (v, want) in [
            (0.0, 0x0000),
            (1.0, 0x3c00),
            (0.5, 0x3800),
            (2.0, 0x4000),
            (65504.0, 0x7bff),
            (1.0e9, 0x7bff),
            (6.103_515_6e-5, 0x0400),
            (5.960_464_5e-8, 0x0001),
        ] {
            assert_eq!(half(v), want, "{v}");
        }
    }

    #[test]
    fn mips_average_light_not_encoded_values_and_keep_leaf_area() {
        let img = Image::new(2, 1, vec![255, 255, 255, 255, 0, 0, 0, 255]);
        let (_, _, px) = mip_chain(&img, Use::Color(false)).pop().unwrap();
        assert!((187..=189).contains(&px[0]), "白と黒の平均は、光の量で半分 (sRGB で 188): {}", px[0]);
        // 4 画素に 1 つだけの葉
        let img = Image::new(64, 64, (0..64 * 64).flat_map(|i| [9, 9, 9, if i % 4 == 0 && (i / 64) % 2 == 0 { 255 } else { 0 }]).collect());
        let area = |px: &[u8]| px.chunks(4).filter(|p| p[3] >= 128).count() as f32 / (px.len() / 4) as f32;
        let small = &mip_chain(&img, Use::Color(true))[2].2;
        assert!(area(small) >= area(&img.rgba), "{}", area(small));
    }

    #[test]
    fn only_objects_whose_shadow_cannot_be_seen_are_skipped() {
        let (eye, forward) = (Vec3::new(0.0, 2.0, 0.0), Vec3::NEG_Z);
        let tan = [0.8, 0.45];
        let planes = [forward * tan[0] + Vec3::X, forward * tan[0] - Vec3::X, forward * tan[1] + Vec3::Y, forward * tan[1] - Vec3::Y]
            .map(Vec3::normalize);
        let sun = Vec3::new(0.6, 0.35, 0.2).normalize();
        let casts = cascades(eye, forward, tan, 500.0, sun, 2048);
        let mut rng = kai_core::geom::noise::Rng::new(5);
        let (mut kept, mut skipped) = (0, 0);
        for _ in 0..4000 {
            let s = Vec4::new(rng.range(-400.0, 400.0), rng.range(-5.0, 40.0), rng.range(-500.0, 200.0), 3.0);
            for c in &casts {
                if can_shade(eye, forward, &planes, c, s) {
                    kept += 1;
                    continue;
                }
                skipped += 1;
                // 影の筋の上に、この段で見える点が 1 つも無い
                for k in 0..600 {
                    let p = s.truncate() - sun * k as f32 - eye;
                    let seen = planes.iter().all(|n| p.dot(*n) > 0.0) && (c.start..c.end).contains(&p.dot(forward));
                    assert!(!seen, "{s} {k}");
                }
            }
        }
        assert!(kept > 1000 && skipped > 4000, "{kept} {skipped}");
    }

    #[test]
    fn cascades_cover_the_view_they_are_responsible_for() {
        let (eye, forward) = (Vec3::new(3.0, 2.0, 5.0), Vec3::new(0.3, -0.1, -0.9).normalize());
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);
        let c = cascades(eye, forward, [0.9, 0.5], 800.0, Vec3::new(0.4, 0.5, 0.3).normalize(), 2048);
        let mut start = 0.0;
        for k in &c {
            for d in [start, (start + k.end) * 0.5, k.end] {
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (0.0, 0.0)] {
                    let p = eye + (forward + right * x * 0.9 + up * y * 0.5) * d;
                    let q = k.matrix.project_point3(p);
                    assert!(q.x.abs() <= 1.01 && q.y.abs() <= 1.01 && (0.0..=1.0).contains(&q.z), "{d} {q}");
                }
            }
            start = k.end;
        }
        assert!((c[3].end - 800.0).abs() < 1.0);
    }
}
