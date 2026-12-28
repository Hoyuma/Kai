//! GPU で気流を解く (ADR 0012、契約 §10)。形を格子に写すのは `kai_geom::flow`、結果の読み方は `kai_core::aero`。

use kai_core::aero::{FlowRun, FlowSolver, FlowWindow};
use kai_core::{KaiError, Result};
use kai_geom::flow::{Domain, is_solid};
use std::time::Duration;
use wgpu::util::DeviceExt;

/// 流れの速さ (格子 / 歩)。音の速さ 0.577 に対して十分に遅くする
const SPEED: f32 = 0.075;
/// 1 度に GPU へ渡す歩数。偶数で、画面が固まらない長さにする
const BATCH: usize = 40;
const WINDOWS: usize = 8;

pub struct GpuFlow;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    n: [u32; 4],
    speed: f32,
    tau: f32,
    smagorinsky: f32,
    sponge: f32,
    wheels: [[f32; 4]; 8],
}

fn gpu(e: impl std::fmt::Display) -> KaiError {
    KaiError::new("gpu", format!("GPU で気流を計算できません: {e}"))
}

impl FlowSolver for GpuFlow {
    fn solve(&self, d: &Domain, passes: f32, progress: &mut dyn FnMut(f32), stop: &dyn Fn() -> bool) -> Result<FlowRun> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(gpu)?;
        let limits = adapter.limits();
        let total = d.cells.len();
        let largest = (total * 19 * 4) as u64;
        if largest > limits.max_buffer_size || largest > limits.max_storage_buffer_binding_size {
            return Err(KaiError::new("limit_exceeded", "この GPU では格子が多すぎます。cells を小さくしてください"));
        }
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }))
                .map_err(gpu)?;
        let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let run = Run::new(&device, &queue, d);
        if pollster::block_on(memory.pop()).is_some() {
            return Err(KaiError::new("limit_exceeded", "GPU のメモリが足りません。cells を小さくしてください"));
        }
        let mut out = run.go(d, passes, progress, stop)?;
        let info = adapter.get_info();
        out.device = format!("{} ({:?})", info.name, info.backend);
        Ok(out)
    }
}

struct Run<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    groups: [wgpu::BindGroup; 2],
    advance: wgpu::ComputePipeline,
    touch: wgpu::ComputePipeline,
    gather: wgpu::ComputePipeline,
    force: wgpu::Buffer,
    mean: wgpu::Buffer,
    flux: wgpu::Buffer,
    sponge: usize,
}

impl<'a> Run<'a> {
    fn new(device: &'a wgpu::Device, queue: &'a wgpu::Queue, d: &Domain) -> Self {
        let total = d.cells.len();
        let storage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
        let empty = |bytes: usize| {
            device.create_buffer(&wgpu::BufferDescriptor { label: None, size: bytes as u64, usage: storage, mapped_at_creation: false })
        };
        let filled =
            |data: &[u8], usage| device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: data, usage });
        let space = [empty(total * 19 * 4), empty(total * 19 * 4)];
        // 一様な流れから始める
        for i in 0..19 {
            let x = [0, 1, -1, 0, 0, 0, 0, 1, -1, 1, -1, 1, -1, 1, -1, 0, 0, 0, 0][i] as f32;
            let w = if i == 0 {
                1.0 / 3.0
            } else if i < 7 {
                1.0 / 18.0
            } else {
                1.0 / 36.0
            };
            let c = -SPEED * x;
            let v = vec![w * (3.0 * c + 4.5 * c * c - 1.5 * SPEED * SPEED); total];
            for s in &space {
                queue.write_buffer(s, (i * total * 4) as u64, bytemuck::cast_slice(&v));
            }
            queue.submit([]);
        }
        let cell = |v: f32, k: usize| (v - d.origin[k]) / d.dx - 0.5;
        let mut wheels = [[0.0, 0.0, 0.0, 1.0]; 8];
        for (w, r) in wheels.iter_mut().zip(&d.wheels) {
            *w = [cell(r[0], 0), cell(r[1], 1), 0.0, r[3] / d.dx];
        }
        let behind = (-d.length * 0.5 - d.origin[0]) / d.dx;
        let sponge = (behind / 3.0).clamp(4.0, 40.0) as usize;
        let params = Params {
            n: [d.n[0] as u32, d.n[1] as u32, d.n[2] as u32, total as u32],
            speed: SPEED,
            // 分子の粘りの分と、揚力の揺れを抑えるための分
            tau: 0.503 + 3.0 * SPEED * (d.length / d.dx) / 3.0e5,
            // 18√2 × Smagorinsky の係数 (0.173) の 2 乗
            smagorinsky: 0.764_212,
            sponge: sponge as f32,
            wheels,
        };
        let cells = filled(bytemuck::cast_slice(&d.cells), storage);
        let near = filled(bytemuck::cast_slice(&d.near), storage);
        let normals = filled(bytemuck::cast_slice(&d.normals), storage);
        let uniform = filled(bytemuck::bytes_of(&params), wgpu::BufferUsages::UNIFORM);
        let (force, mean, flux) = (empty(d.near.len() * 16), empty(total * 16), empty(total * 16));
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("flow"),
            source: wgpu::ShaderSource::Wgsl(include_str!("flow.wgsl").into()),
        });
        let entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: match binding {
                    3 => wgpu::BufferBindingType::Uniform,
                    1 | 6 | 7 | 8 => wgpu::BufferBindingType::Storage { read_only: false },
                    _ => wgpu::BufferBindingType::Storage { read_only: true },
                },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &std::array::from_fn::<_, 9, _>(|i| entry(i as u32)),
        });
        let pipes = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipe = |name| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(&pipes),
                module: &module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let group = |a: &wgpu::Buffer, b: &wgpu::Buffer| {
            let all = [a, b, &cells, &uniform, &near, &normals, &force, &mean, &flux];
            let entries: [_; 9] = std::array::from_fn(|i| wgpu::BindGroupEntry { binding: i as u32, resource: all[i].as_entire_binding() });
            device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &layout, entries: &entries })
        };
        let groups = [group(&space[0], &space[1]), group(&space[1], &space[0])];
        Self { device, queue, groups, advance: pipe("advance"), touch: pipe("touch"), gather: pipe("gather"), force, mean, flux, sponge }
    }

    fn wait(&self) -> Result<()> {
        self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(Duration::from_secs(30)) }).map(|_| ()).map_err(gpu)
    }

    fn read(&self, b: &wgpu::Buffer) -> Result<Vec<f32>> {
        let copy = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: b.size(),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut e = self.device.create_command_encoder(&Default::default());
        e.copy_buffer_to_buffer(b, 0, &copy, 0, b.size());
        self.queue.submit([e.finish()]);
        copy.map_async(wgpu::MapMode::Read, .., |_| {});
        self.wait()?;
        let data = copy.get_mapped_range(..).map_err(gpu)?;
        Ok(bytemuck::cast_slice(&data).to_vec())
    }

    fn go(&self, d: &Domain, passes: f32, progress: &mut dyn FnMut(f32), stop: &dyn Fn() -> bool) -> Result<FlowRun> {
        let total = d.cells.len();
        // 前半は流れが落ち着くのを待ち、後半を同じ長さの区間に分けて平均する
        let window = ((passes * d.n[0] as f32 / SPEED) as usize / 2 / WINDOWS).div_ceil(BATCH) * BATCH;
        let warm = window * WINDOWS;
        let steps = warm * 2;
        let groups = total.div_ceil(256) as u32;
        let (gx, gy) = if groups <= 65535 { (groups, 1) } else { (32768, groups.div_ceil(32768)) };
        let mut windows = Vec::with_capacity(WINDOWS);
        let mut last = Sum::default();
        for s in (0..steps).step_by(BATCH) {
            if stop() {
                return Err(KaiError::new("cancelled", "中止しました"));
            }
            let mut e = self.device.create_command_encoder(&Default::default());
            {
                let mut c = e.begin_compute_pass(&Default::default());
                for k in 0..BATCH {
                    c.set_bind_group(0, &self.groups[k % 2], &[]);
                    c.set_pipeline(&self.advance);
                    c.dispatch_workgroups(gx, gy, 1);
                    // 1 歩ごとに裏返る揺れを拾わないよう、続く 2 歩を取る
                    if s >= warm && k % (BATCH / 2) >= BATCH / 2 - 2 {
                        c.set_bind_group(0, &self.groups[(k + 1) % 2], &[]);
                        c.set_pipeline(&self.touch);
                        c.dispatch_workgroups((d.near.len() as u32).div_ceil(256), 1, 1);
                        c.set_pipeline(&self.gather);
                        c.dispatch_workgroups(gx, gy, 1);
                    }
                }
            }
            self.queue.submit([e.finish()]);
            self.wait()?;
            progress((s + BATCH) as f32 / steps as f32);
            if s >= warm && (s + BATCH - warm).is_multiple_of(window) {
                let now = self.balance(d, &self.read(&self.flux)?, ((s + BATCH - warm) / BATCH * 4) as f64);
                windows.push(now.since(&last, d));
                last = now;
            }
        }
        let force = self.read(&self.force)?;
        let samples = f64::from(force[3]);
        let pushed: f64 = force.as_chunks::<4>().0.iter().map(|f| f64::from(f[0])).sum();
        let surface_drag = -pushed / samples * area(d);
        if !surface_drag.is_finite() || windows.iter().any(|w: &FlowWindow| !w.drag.is_finite() || !w.lift.is_finite()) {
            return Err(KaiError::new("engine_failed", "気流の計算が発散しました。cells を変えてください"));
        }
        let png = picture(d, &self.read(&self.mean)?)?;
        Ok(FlowRun { steps, windows, surface_drag, png, device: String::new() })
    }

    /// 形から離れた境界で、空気が失った勢いを集める。
    fn balance(&self, d: &Domain, flux: &[f32], samples: f64) -> Sum {
        let at = |x: usize, y: usize, z: usize, k: usize| f64::from(flux[d.id(x, y, z) * 4 + k]);
        let (x1, x2) = (self.sponge + 12, d.n[0] - 12);
        let place = |x: usize| f64::from(d.at(x, 0, 0).x);
        let (floor, roof) = (f64::from(d.origin[1]), f64::from(d.origin[1] + d.n[1] as f32 * d.dx));
        let mut s = Sum { samples, ..Default::default() };
        // (x, y) を通って入る、横と縦の勢い
        let mut add = |sign: f64, x: f64, y: f64, along: f64, up: f64| {
            s.drag -= sign * along;
            s.lift += sign * up;
            s.pitch += sign * (x * up - y * along);
        };
        let mut mass = 0.0;
        for z in 0..d.n[2] {
            for y in 0..d.n[1] {
                let h = f64::from(d.at(0, y, 0).y);
                for (x, sign) in [(x1, 1.0), (x2, -1.0)] {
                    add(sign, place(x), h, at(x, y, z, 0), at(x, y, z, 2));
                    mass += sign * at(x, y, z, 3);
                }
            }
            for x in x1..=x2 {
                // 端の面は半分だけ含まれる
                let w = if x == x1 || x == x2 { 0.5 } else { 1.0 };
                add(w, place(x), floor, 0.0, at(x, 0, z, 1));
                add(-w, place(x), roof, 0.0, at(x, d.n[1] - 1, z, 1));
            }
        }
        s.mass = mass;
        s
    }
}

/// 格子での力を、動圧で割った面積 (m²) に直す係数。
fn area(d: &Domain) -> f64 {
    let sides = if d.half { 2.0 } else { 1.0 };
    sides * f64::from(d.dx * d.dx) / (0.5 * f64::from(SPEED * SPEED))
}

#[derive(Default)]
struct Sum {
    drag: f64,
    lift: f64,
    pitch: f64,
    mass: f64,
    samples: f64,
}

impl Sum {
    fn since(&self, o: &Sum, d: &Domain) -> FlowWindow {
        let k = area(d) / (self.samples - o.samples);
        FlowWindow {
            drag: (self.drag - o.drag) * k,
            lift: (self.lift - o.lift) * k,
            pitch: (self.pitch - o.pitch) * k,
            leak: (self.mass - o.mass) * k * 0.5 * f64::from(SPEED),
        }
    }
}

/// 断面ごとの空気の速さ。上から順に `Domain::slices` を並べる。
fn picture(d: &Domain, mean: &[f32]) -> Result<Vec<u8>> {
    let cell = |v: f32| ((v - d.origin[0]) / d.dx).clamp(0.0, d.n[0] as f32) as usize;
    let (x0, x1) = (cell(-d.length * 1.05), cell(d.length * 0.75));
    let zoom = (1400 / (x1 - x0)).max(1) as u32;
    let rows = d.n[1];
    let mut img = image::RgbImage::new((x1 - x0) as u32, (rows * d.slices.len()) as u32);
    for (px, py, out) in img.enumerate_pixels_mut() {
        let (z, y) = (d.slices[py as usize / rows], rows - 1 - py as usize % rows);
        let c = d.id(x0 + px as usize, y, z);
        *out = image::Rgb(if is_solid(d.cells[c]) {
            if d.cells[c] == 1 { [225; 3] } else { [150; 3] }
        } else {
            let v = &mean[c * 4..c * 4 + 4];
            let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() / v[3].max(1.0) / SPEED;
            colour(speed / 1.5)
        });
    }
    let img = image::imageops::resize(&img, img.width() * zoom, img.height() * zoom, image::imageops::FilterType::Nearest);
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).map_err(gpu)?;
    Ok(out.into_inner())
}

/// 止まった空気が紺、流れと同じ速さが緑と黄の間、1.5 倍が赤。
fn colour(v: f32) -> [u8; 3] {
    const STOPS: [[f32; 3]; 5] =
        [[20.0, 20.0, 60.0], [30.0, 110.0, 200.0], [60.0, 200.0, 170.0], [240.0, 220.0, 80.0], [230.0, 60.0, 30.0]];
    let t = v.clamp(0.0, 1.0) * 4.0;
    let i = (t as usize).min(3);
    std::array::from_fn(|k| (STOPS[i][k] + (STOPS[i + 1][k] - STOPS[i][k]) * (t - i as f32)) as u8)
}
