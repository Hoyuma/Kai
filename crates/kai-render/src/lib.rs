//! 界の独自レンダラー。画面と、画面なしのプレビューで同じ描画を使う。

mod camera;
mod headless;
mod near;
mod open;
mod world;

pub use camera::Camera;
pub use headless::{Headless, WorldTimes, shared_gpu};
pub use wgpu;
pub use world::WorldScene;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use kai_core::geom::{Bounds, Material, Model};
use std::collections::HashMap;
use wgpu::util::DeviceExt;

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
const SHADOW_SIZE: u32 = 2048;
/// 界が形状のために使う GPU メモリの上限。8 GB の GPU で、ほかのアプリの分を残す。
pub const GEOMETRY_BUDGET: u64 = 3 * 1024 * 1024 * 1024;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    light_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    forward: [f32; 4],
    light_dir: [f32; 4],
    grid: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Object {
    world: [[f32; 4]; 4],
    normal: [[f32; 4]; 4],
    base_color: [f32; 4],
    params: [f32; 4],
    emissive: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    p: [f32; 3],
    n: [f32; 3],
}
/// 2 組の UV。世界だけが使うので別の列に置き、造形の頂点を太らせない
type Uv = [[f32; 2]; 2];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LineVertex {
    p: [f32; 3],
    c: [f32; 4],
}

struct GpuPart {
    vertices: wgpu::Buffer,
    uvs: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    edges: Option<(wgpu::Buffer, u32)>,
    material: Material,
    glass_center: Vec3,
    /// 世界を描くときに初めて送る
    textures: Option<world::PartTextures>,
}

struct GpuModel {
    parts: Vec<GpuPart>,
    bounds: Option<Bounds>,
    bytes: u64,
    used: u64,
}

struct Targets {
    size: [u32; 2],
    color: wgpu::Texture,
    resolve: wgpu::TextureView,
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
}

/// 描く 1 つのモデル。`key` が同じなら GPU 上の形状を使い回す。
pub struct Item<'a> {
    pub key: &'a str,
    pub model: &'a Model,
    pub world: Mat4,
    pub material: Option<&'a Material>,
    pub selected: bool,
    /// 面を描かず、辺だけを重ねる (比較用)
    pub ghost: bool,
    pub bounds: Option<Bounds>,
}

impl Item<'_> {
    /// 親からの分も含めて、鏡像になっているか。
    fn mirrored(&self) -> bool {
        self.world.determinant() < 0.0
    }
}

pub struct Scene<'a> {
    pub items: Vec<Item<'a>>,
    pub camera: Camera,
    pub wireframe: bool,
    pub grid: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Stats {
    pub triangles: u64,
    pub draws: u32,
    /// 形状とテクスチャ
    pub geometry_bytes: u64,
    /// 世界の描画だけ: 視野に入った数 / 全体の数
    pub visible: u32,
    pub instances: u32,
    /// 影などを含む、全部のパスで描いた三角形
    pub submitted: u64,
    /// 近くを映している物の数と、この 1 枚のために撮り直した写しの数
    pub reflections: u32,
    pub reflections_made: u32,
    /// まだ撮っていないか、古くなった写し。残っていれば、続けて描くと新しくなる
    pub reflections_waiting: u32,
    /// 写しに使っている GPU メモリ (バイト)
    pub reflection_bytes: u64,
    /// 空の見え方 (契約 §18): 撮り直した数、残っている数、GPU メモリ (バイト)
    pub open_made: u32,
    pub open_waiting: u32,
    pub open_bytes: u64,
    /// 灯の影を撮り直した灯数と、深度画像の容量 (バイト)
    pub lamp_updates: u32,
    pub lamp_bytes: u64,
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// [ふつう, 鏡像]。鏡像の変換では面の表裏が入れ替わる
    solid: [wgpu::RenderPipeline; 2],
    double: [wgpu::RenderPipeline; 2],
    glass: [[wgpu::RenderPipeline; 2]; 2],
    wire: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    floor: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    global_bind: wgpu::BindGroup,
    shadow_bind: wgpu::BindGroup,
    shadow_view: wgpu::TextureView,
    object_layout: wgpu::BindGroupLayout,
    objects: (wgpu::Buffer, wgpu::BindGroup, u64),
    lines: (wgpu::Buffer, u64),
    stride: u64,
    targets: Option<Targets>,
    models: HashMap<String, GpuModel>,
    frame: u64,
    world: Option<world::World>,
    /// 形状に使ってよい GPU メモリ (バイト)
    pub budget: u64,
    /// 1 枚ごとに撮り直してよい写しの数。静止画では全部。画面では、手が止まらないよう減らす
    pub reflections_per_frame: usize,
    pub stats: Stats,
}

impl Renderer {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let uniform = |binding, dynamic, size: usize| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: dynamic,
                min_binding_size: wgpu::BufferSize::new(size as u64),
            },
            count: None,
        };
        let layout = |entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries })
        };
        let g_size = size_of::<Globals>();
        let shadow_layout = layout(&[uniform(0, false, g_size)]);
        let global_layout = layout(&[
            uniform(0, false, g_size),
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                count: None,
            },
        ]);
        let object_layout = layout(&[uniform(0, true, size_of::<Object>())]);
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: g_size as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_view = texture(
            &device,
            [SHADOW_SIZE; 2],
            DEPTH,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            &[],
        )
        .create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shadow_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &shadow_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }],
        });
        let global_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &global_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&shadow_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let pl = |a: &wgpu::BindGroupLayout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(a), Some(&object_layout)],
                immediate_size: 0,
            })
        };
        let (main_pl, shadow_pl) = (pl(&global_layout), pl(&shadow_layout));
        let mesh_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
        let line_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];
        let build = |front_face, vs: &str, fs: Option<&str>, topology, cull, line: bool, write: bool, blend: bool| {
            let (stride, attributes): (usize, &[wgpu::VertexAttribute]) =
                if line { (size_of::<LineVertex>(), &line_attrs) } else { (size_of::<Vertex>(), &mesh_attrs) };
            let targets = [Some(wgpu::ColorTargetState {
                format: COLOR,
                blend: blend.then_some(if fs == Some("fs_mesh") {
                    wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING
                } else {
                    wgpu::BlendState::ALPHA_BLENDING
                }),
                write_mask: wgpu::ColorWrites::ALL,
            })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(if fs.is_some() { &main_pl } else { &shadow_pl }),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: stride as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes,
                    })],
                },
                primitive: wgpu::PrimitiveState { topology, front_face, cull_mode: cull, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: if fs.is_some() { SAMPLES } else { 1 }, ..Default::default() },
                fragment: fs.map(|f| wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(f),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        use wgpu::PrimitiveTopology::{LineList, TriangleList};
        let make =
            |vs: &str, fs, topology, cull, line, write, blend| build(wgpu::FrontFace::Ccw, vs, fs, topology, cull, line, write, blend);
        let both = |cull| {
            [wgpu::FrontFace::Ccw, wgpu::FrontFace::Cw]
                .map(|f| build(f, "vs_mesh", Some("fs_mesh"), TriangleList, cull, false, true, false))
        };
        let solid = both(Some(wgpu::Face::Back));
        let double = both(None);
        let glass = [Some(wgpu::Face::Back), None].map(|cull| {
            [wgpu::FrontFace::Ccw, wgpu::FrontFace::Cw]
                .map(|f| build(f, "vs_mesh", Some("fs_mesh"), TriangleList, cull, false, false, true))
        });
        let wire = make("vs_wire", Some("fs_wire"), LineList, None, false, true, true);
        let line = make("vs_line", Some("fs_line"), LineList, None, true, false, true);
        let floor = make("vs_line", Some("fs_floor"), TriangleList, None, true, false, true);
        let shadow = make("vs_shadow", None, TriangleList, None, false, true, false);
        let stride = (size_of::<Object>() as u64).next_multiple_of(u64::from(device.limits().min_uniform_buffer_offset_alignment));
        let objects = object_buffer(&device, &object_layout, stride, 64);
        let lines = (line_buffer(&device, 1024), 1024);
        Self {
            device,
            queue,
            solid,
            double,
            glass,
            wire,
            line,
            floor,
            shadow,
            globals,
            global_bind,
            shadow_bind,
            shadow_view,
            object_layout,
            objects,
            lines,
            stride,
            targets: None,
            models: HashMap::new(),
            frame: 0,
            world: None,
            budget: GEOMETRY_BUDGET,
            reflections_per_frame: usize::MAX,
            stats: Stats::default(),
        }
    }

    /// `need` バイトを確保できるよう、しばらく描いていない形状から順に下ろす。
    fn reserve(&mut self, need: u64) -> Result<(), String> {
        while self.bytes() + need > self.budget {
            let old = self.models.iter().filter(|(_, m)| m.used + 1 < self.frame).min_by_key(|(_, m)| m.used).map(|(k, _)| k.clone());
            match old {
                Some(k) => self.models.remove(&k),
                None => return Err(format!("GPU メモリの上限 ({} MiB) を超えるため表示できません", self.budget >> 20)),
            };
        }
        Ok(())
    }

    /// 形状を GPU へ送る。予算や装置の上限を超えるなら、送らずに理由を返す。
    pub fn upload(&mut self, key: &str, model: &Model) -> Result<(), String> {
        if self.models.contains_key(key) {
            return Ok(());
        }
        let need: u64 = model
            .parts
            .iter()
            .map(|p| (p.mesh.positions.len() * (size_of::<Vertex>() + size_of::<Uv>()) + p.mesh.indices.len() * 4) as u64)
            .sum();
        self.reserve(need)?;
        let limit = self.device.limits().max_buffer_size;
        let mut parts = Vec::with_capacity(model.parts.len());
        for p in &model.parts {
            let m = &p.mesh;
            if m.indices.is_empty() {
                continue;
            }
            if (m.positions.len() * size_of::<Vertex>()) as u64 > limit || (m.indices.len() * 8) as u64 > limit {
                return Err(format!("部品「{}」が大きすぎて GPU に載りません", p.name));
            }
            let v: Vec<Vertex> = m.positions.iter().zip(&m.normals).map(|(p, n)| Vertex { p: *p, n: *n }).collect();
            let at = |set: &Vec<[f32; 2]>, i: usize| set.get(i).copied().unwrap_or_default();
            let uvs: Vec<Uv> = (0..m.positions.len()).map(|i| [at(&m.uvs, i), at(&m.uvs1, i)]).collect();
            parts.push(GpuPart {
                vertices: self.buffer(bytemuck::cast_slice(&v), wgpu::BufferUsages::VERTEX),
                uvs: self.buffer(bytemuck::cast_slice(&uvs), wgpu::BufferUsages::VERTEX),
                indices: self.buffer(bytemuck::cast_slice(&m.indices), wgpu::BufferUsages::INDEX),
                count: m.indices.len() as u32,
                edges: None,
                material: p.material.clone(),
                glass_center: p
                    .material
                    .preview_glass()
                    .and_then(|_| kai_core::geom::measure::bounds_of(m, Mat4::IDENTITY))
                    .map_or(Vec3::ZERO, |b| b.center()),
                textures: None,
            });
        }
        self.models.insert(
            key.to_owned(),
            GpuModel { parts, bounds: kai_core::geom::measure::model_bounds(model, Mat4::IDENTITY), bytes: need, used: self.frame },
        );
        Ok(())
    }

    fn buffer(&self, contents: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
        self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents, usage })
    }

    pub fn bytes(&self) -> u64 {
        self.models.values().map(|m| m.bytes).sum()
    }

    fn ensure_edges(&mut self, key: &str, model: &Model) -> Result<(), String> {
        let Some(g) = self.models.get(key) else { return Ok(()) };
        if g.parts.iter().all(|p| p.edges.is_some()) {
            return Ok(());
        }
        // 辺は多くても三角形 1 枚につき 3 本。確保する前に、多めの見積もりで予算を確かめる
        self.reserve(model.parts.iter().map(|p| (p.mesh.indices.len() * size_of::<[u32; 2]>()) as u64).sum())?;
        let made: Vec<_> = model
            .parts
            .iter()
            .filter(|p| !p.mesh.indices.is_empty())
            .map(|p| {
                let mut e: Vec<[u32; 2]> = p
                    .mesh
                    .indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]])
                    .map(|[a, b]| [a.min(b), a.max(b)])
                    .collect();
                e.sort_unstable();
                e.dedup();
                (self.buffer(bytemuck::cast_slice(&e), wgpu::BufferUsages::INDEX), e.len() as u32 * 2, (e.len() * 8) as u64)
            })
            .collect();
        let g = self.models.get_mut(key).expect("uploaded");
        for (p, (b, n, bytes)) in g.parts.iter_mut().zip(made) {
            p.edges = Some((b, n));
            g.bytes += bytes;
        }
        Ok(())
    }

    /// 画面へ貼るためのテクスチャ。大きさが変わったときだけ作り直し、true を返す。
    pub fn resize(&mut self, size: [u32; 2]) -> bool {
        let max = self.device.limits().max_texture_dimension_2d;
        let size = size.map(|v| v.clamp(1, max));
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return false;
        }
        let attach = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let color = texture(
            &self.device,
            size,
            wgpu::TextureFormat::Rgba8Unorm,
            1,
            attach | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            &[COLOR],
        );
        self.targets = Some(Targets {
            size,
            resolve: color.create_view(&wgpu::TextureViewDescriptor { format: Some(COLOR), usage: Some(attach), ..Default::default() }),
            color,
            msaa: texture(&self.device, size, COLOR, SAMPLES, attach, &[]).create_view(&Default::default()),
            depth: texture(&self.device, size, DEPTH, SAMPLES, attach, &[]).create_view(&Default::default()),
        });
        true
    }

    /// UI 用の (ガンマのままの) 見え方。
    pub fn output(&self) -> Option<wgpu::TextureView> {
        self.targets.as_ref().map(|t| t.color.create_view(&Default::default()))
    }

    pub(crate) fn output_texture(&self) -> &wgpu::Texture {
        &self.targets.as_ref().expect("resize してから使う").color
    }

    /// 描けなかったものがあれば理由を返す。
    pub fn render(&mut self, scene: &Scene) -> Vec<String> {
        self.draw_model(scene, true)
    }

    // 寸法を見比べる四方向の絵では、形の外側に床の影を付けない。
    fn draw_model(&mut self, scene: &Scene, floor: bool) -> Vec<String> {
        self.frame += 1;
        let mut problems = Vec::new();
        let mut items = Vec::new();
        for it in &scene.items {
            match self.upload(it.key, it.model) {
                Ok(()) => {
                    // 先に「使用中」にして、辺の分を空けるときに自分自身が下ろされないようにする
                    self.models.get_mut(it.key).expect("uploaded").used = self.frame;
                    if (scene.wireframe || it.ghost)
                        && let Err(e) = self.ensure_edges(it.key, it.model)
                    {
                        problems.push(e);
                    }
                    items.push(it);
                }
                Err(e) => problems.push(e),
            }
        }
        let Some(t) = &self.targets else { return problems };
        let aspect = t.size[0] as f32 / t.size[1] as f32;
        let cam = &scene.camera;
        let bounds = items.iter().filter_map(|i| i.bounds).fold(None, |a, b| Some(Bounds::union(a, b)));

        // 光はシーン全体を包む平行光。床に落ちる影も入るように少し広げる
        let light = Vec3::new(0.45, 0.85, 0.55).normalize();
        let (c, r) = bounds.map_or((Vec3::ZERO, 1.0), |b| (b.center(), b.radius().max(1.0e-3)));
        let lr = r * 1.6;
        let (lx, lb) = (Vec3::Y.cross(light).normalize(), light);
        let ly = lb.cross(lx);
        let lview = Mat4::from_cols(
            Vec3::new(lx.x, ly.x, lb.x).extend(0.0),
            Vec3::new(lx.y, ly.y, lb.y).extend(0.0),
            Vec3::new(lx.z, ly.z, lb.z).extend(0.0),
            Vec3::new(-lx.dot(c), -ly.dot(c), -lb.dot(c)).extend(1.0),
        );
        let depth = lr * 4.0;
        let lproj =
            Mat4::from_cols_array(&[1.0 / lr, 0.0, 0.0, 0.0, 0.0, 1.0 / lr, 0.0, 0.0, 0.0, 0.0, -1.0 / depth, 0.0, 0.0, 0.0, 0.5, 1.0]);

        let step = 10f32.powf((cam.distance / 3.0).log10().floor()).clamp(1.0e-3, 1.0e4);
        let fwd = -cam.back();
        let g = Globals {
            view_proj: cam.view_proj(aspect).to_cols_array_2d(),
            light_proj: (lproj * lview).to_cols_array_2d(),
            eye: cam.eye().extend(if cam.ortho { 1.0 } else { 0.0 }).to_array(),
            forward: fwd.extend(cam.target.x).to_array(),
            light_dir: light.extend(0.0).to_array(),
            grid: [step * 10.0, step * 48.0, lr * 2.0 / SHADOW_SIZE as f32 * 1.5, cam.target.z],
        };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));

        // 1 つの部品につき、面用と線用の 2 つの設定を置く
        let mut glass = Vec::new();
        let mut objs: Vec<Object> = Vec::new();
        self.stats = Stats { geometry_bytes: self.bytes(), ..Default::default() };
        for it in &items {
            let normal = it.world.inverse().transpose();
            for p in &self.models[it.key].parts {
                let m = it.material.unwrap_or(&p.material);
                let optics = m.preview_glass();
                if optics.is_some() && !scene.wireframe && !it.ghost {
                    let depth = fwd.dot(it.world.transform_point3(p.glass_center));
                    let pipeline = &self.glass[usize::from(m.double_sided)][usize::from(it.mirrored())];
                    glass.push((depth, pipeline, p, (objs.len() as u64 * self.stride) as u32));
                }
                let [opacity, transmission] = optics.unwrap_or_default();
                let base = Object {
                    world: it.world.to_cols_array_2d(),
                    normal: normal.to_cols_array_2d(),
                    base_color: m.base_color,
                    params: [m.metallic, m.roughness, opacity, transmission],
                    emissive: [m.emissive[0], m.emissive[1], m.emissive[2], 0.0],
                };
                let wire = if it.ghost {
                    [0.95, 0.55, 0.16, 0.55]
                } else if it.selected {
                    [0.10, 0.55, 0.70, 1.0]
                } else {
                    [0.55, 0.60, 0.66, 0.9]
                };
                objs.push(base);
                objs.push(Object { base_color: wire, ..base });
                self.stats.triangles += u64::from(p.count / 3);
                self.stats.draws += 1;
            }
        }
        if objs.is_empty() {
            objs.push(Object::zeroed());
        }
        let need = objs.len() as u64;
        if need > self.objects.2 {
            self.objects = object_buffer(&self.device, &self.object_layout, self.stride, need.next_power_of_two());
        }
        let mut raw = vec![0u8; (need * self.stride) as usize];
        for (i, o) in objs.iter().enumerate() {
            let at = i * self.stride as usize;
            raw[at..at + size_of::<Object>()].copy_from_slice(bytemuck::bytes_of(o));
        }
        self.queue.write_buffer(&self.objects.0, 0, &raw);

        let mut lines = Vec::new();
        if scene.grid {
            grid_lines(&mut lines, cam.target, step);
        }
        for it in items.iter().filter(|i| i.selected) {
            if let Some(b) = it.bounds {
                box_lines(&mut lines, &b);
            }
        }
        let line_count = lines.len() as u32;
        // 床の四角形は影が届く範囲だけ
        let fr = r * 5.0;
        for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            lines.push(LineVertex { p: [c.x + x * fr, 0.0, c.z + z * fr], c: [0.0; 4] });
        }
        if lines.len() as u64 > self.lines.1 {
            let n = (lines.len() as u64).next_power_of_two();
            self.lines = (line_buffer(&self.device, n), n);
        }
        self.queue.write_buffer(&self.lines.0, 0, bytemuck::cast_slice(&lines));

        let mut enc = self.device.create_command_encoder(&Default::default());
        let depth_ops = |view, store| {
            Some(wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store }),
                stencil_ops: None,
            })
        };
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow"),
                depth_stencil_attachment: depth_ops(&self.shadow_view, wgpu::StoreOp::Store),
                ..Default::default()
            });
            pass.set_pipeline(&self.shadow);
            pass.set_bind_group(0, &self.shadow_bind, &[]);
            if !scene.wireframe {
                self.draw(&mut pass, &items, 0, |it, m| !it.ghost && m.world_opacity().is_none(), None);
            }
        }
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.msaa,
                    depth_slice: None,
                    resolve_target: Some(&t.resolve),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.024, g: 0.027, b: 0.031, a: 1.0 }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: depth_ops(&t.depth, wgpu::StoreOp::Discard),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.global_bind, &[]);
            if !scene.wireframe {
                for (k, mirrored) in [false, true].into_iter().enumerate() {
                    pass.set_pipeline(&self.solid[k]);
                    self.draw(
                        &mut pass,
                        &items,
                        0,
                        |it, m| !it.ghost && m.world_opacity().is_none() && !m.double_sided && it.mirrored() == mirrored,
                        None,
                    );
                    pass.set_pipeline(&self.double[k]);
                    self.draw(
                        &mut pass,
                        &items,
                        0,
                        |it, m| !it.ghost && m.world_opacity().is_none() && m.double_sided && it.mirrored() == mirrored,
                        None,
                    );
                }
            }
            pass.set_bind_group(1, &self.objects.1, &[0]);
            pass.set_vertex_buffer(0, self.lines.0.slice(..));
            if floor && !scene.wireframe && cam.eye().y > 0.0 && bounds.is_some_and(|b| b.max[1] > 0.0) {
                pass.set_pipeline(&self.floor);
                pass.draw(line_count..line_count + 6, 0..1);
            }
            pass.set_pipeline(&self.line);
            pass.draw(0..line_count, 0..1);
            glass.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (_, pipeline, part, offset) in glass {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(1, &self.objects.1, &[offset]);
                pass.set_vertex_buffer(0, part.vertices.slice(..));
                pass.set_index_buffer(part.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..part.count, 0, 0..1);
            }
            pass.set_pipeline(&self.wire);
            self.draw(&mut pass, &items, 1, |it, _| scene.wireframe || it.ghost, Some(()));
        }
        self.queue.submit([enc.finish()]);
        problems
    }

    /// `slot` は 0 が面用、1 が線用の設定。`edges` があれば辺を描く。
    fn draw(&self, pass: &mut wgpu::RenderPass, items: &[&Item], slot: u64, want: impl Fn(&Item, &Material) -> bool, edges: Option<()>) {
        let mut i = 0u64;
        for it in items {
            for p in &self.models[it.key].parts {
                let offset = ((i * 2 + slot) * self.stride) as u32;
                i += 1;
                if !want(it, it.material.unwrap_or(&p.material)) {
                    continue;
                }
                pass.set_bind_group(1, &self.objects.1, &[offset]);
                pass.set_vertex_buffer(0, p.vertices.slice(..));
                let (buf, n) = match (&edges, &p.edges) {
                    (None, _) => (&p.indices, p.count),
                    (Some(()), Some((b, n))) => (b, *n),
                    _ => continue,
                };
                pass.set_index_buffer(buf.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..n, 0, 0..1);
            }
        }
    }
}

fn texture(
    d: &wgpu::Device,
    size: [u32; 2],
    format: wgpu::TextureFormat,
    sample_count: u32,
    usage: wgpu::TextureUsages,
    view_formats: &[wgpu::TextureFormat],
) -> wgpu::Texture {
    d.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats,
    })
}

fn object_buffer(d: &wgpu::Device, layout: &wgpu::BindGroupLayout, stride: u64, n: u64) -> (wgpu::Buffer, wgpu::BindGroup, u64) {
    let b = d.create_buffer(&wgpu::BufferDescriptor {
        label: Some("objects"),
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
                size: wgpu::BufferSize::new(size_of::<Object>() as u64),
            }),
        }],
    });
    (b, bind, n)
}

fn line_buffer(d: &wgpu::Device, n: u64) -> wgpu::Buffer {
    d.create_buffer(&wgpu::BufferDescriptor {
        label: Some("lines"),
        size: n * size_of::<LineVertex>() as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Y = 0 の格子と軸。間隔は 10 の累乗 (m) で、見ている距離に合わせて変わる。
fn grid_lines(out: &mut Vec<LineVertex>, center: Vec3, step: f32) {
    const N: i32 = 50;
    let (cx, cz) = ((center.x / step).round() as i64, (center.z / step).round() as i64);
    let ext = step * N as f32;
    let mut seg = |a: [f32; 3], b: [f32; 3], c: [f32; 4]| {
        // 途中で薄くなるよう、長い線を分ける
        for i in 0..10 {
            let at = |t: f32| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
            out.push(LineVertex { p: at(i as f32 / 10.0), c });
            out.push(LineVertex { p: at((i + 1) as f32 / 10.0), c });
        }
    };
    for i in -N..=N {
        let (ix, iz) = (cx + i64::from(i), cz + i64::from(i));
        let (x, z) = (ix as f32 * step, iz as f32 * step);
        let (x0, x1, z0, z1) = (cx as f32 * step - ext, cx as f32 * step + ext, cz as f32 * step - ext, cz as f32 * step + ext);
        let shade = |k: i64| if k % 10 == 0 { [0.42, 0.45, 0.49, 0.55] } else { [0.30, 0.33, 0.36, 0.28] };
        // 軸の上の線は色を付ける (X 赤、Z 青)
        seg([x, 0.0, z0], [x, 0.0, z1], if ix == 0 { [0.12, 0.26, 0.62, 0.95] } else { shade(ix) });
        seg([x0, 0.0, z], [x1, 0.0, z], if iz == 0 { [0.55, 0.09, 0.08, 0.95] } else { shade(iz) });
    }
    let c = [0.13, 0.45, 0.14, -0.95];
    out.extend([LineVertex { p: [0.0; 3], c }, LineVertex { p: [0.0, step * 2.0, 0.0], c }]);
}

fn box_lines(out: &mut Vec<LineVertex>, b: &Bounds) {
    let c = b.corners();
    for (i, j) in [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)] {
        for k in [i, j] {
            out.push(LineVertex { p: c[k].to_array(), c: [0.10, 0.55, 0.70, -0.9] });
        }
    }
}
