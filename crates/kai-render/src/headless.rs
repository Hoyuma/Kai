use crate::{Camera, Item, Renderer, Scene, WorldScene};
use kai_core::geom::{Bounds, measure::model_bounds};
use kai_core::movie::{Sequence, Shot};
use kai_core::window::{Panorama, PanoramaRequest, faces};
use kai_core::world::{Quality, View, WorldImage, WorldRequest};
use kai_core::{KaiError, PreviewRenderer, PreviewRequest, Result};
use std::sync::Mutex;

/// 画面を持たない描画。MCP と CLI のプレビューに使う。GPU は初めて描くときに開く。
#[derive(Default)]
pub struct Headless(Mutex<Option<(wgpu::Device, wgpu::Queue, String)>>);

/// 描いた 1 枚: 画面の色 (RGBA8)、頼まれたときだけ線形の値、描いた量、描けなかったもの
pub type Drawn = (Vec<u8>, Option<Vec<[f32; 3]>>, crate::Stats, Vec<String>);

/// 世界を続けて描いた時間。
pub struct WorldTimes {
    /// 最後の 1 枚。映り込みの数だけは、回す前の視点のもの
    pub stats: crate::Stats,
    /// 1 枚ごとの [CPU で命令を作る, GPU, 全体] (ms)
    pub frames: Vec<[f64; 3]>,
    /// 映り込みの写し 1 つを撮り直す GPU の時間 (ms)
    pub reflection_ms: f64,
    /// 空の見え方の地図を全部撮り直す GPU の時間 (ms)
    pub open_ms: f64,
    pub problems: Vec<String>,
}

/// プロセスの中で 1 つだけ開く GPU。開くのに 1 秒以上かかるうえ、十数個を同時に開け閉めすると、ドライバーの中で止まることがある。
static SHARED: Mutex<Option<(wgpu::Device, wgpu::Queue, String)>> = Mutex::new(None);

fn gpu_error(e: impl std::fmt::Display) -> KaiError {
    KaiError::new("gpu", format!("GPU を使えません: {e}"))
}

/// プロセスで共有する GPU。初めて呼んだときに開く。気流の計算 (`kai-flow`) にもこれを渡す。
pub fn shared_gpu() -> Result<(wgpu::Device, wgpu::Queue, String)> {
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    if shared.is_none() {
        *shared = Some(Headless::open()?);
    }
    Ok(shared.clone().expect("set"))
}

impl Headless {
    fn open() -> Result<(wgpu::Device, wgpu::Queue, String)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(gpu_error)?;
        let (d, q) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            // 描画の時間を GPU の側で測る。無くても動く
            required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
            ..Default::default()
        }))
        .map_err(gpu_error)?;
        let i = adapter.get_info();
        Ok((d, q, format!("{} ({:?})", i.name, i.backend)))
    }

    pub fn adapter(&self) -> Result<String> {
        let mut g = self.0.lock().unwrap();
        if g.is_none() {
            *g = Some(shared_gpu()?);
        }
        Ok(g.as_ref().expect("set").2.clone())
    }

    /// 画面なしのレンダラーを直接使う (計測とテスト用)。
    pub fn renderer(&self) -> Result<Renderer> {
        self.adapter()?;
        let g = self.0.lock().unwrap();
        let (device, queue, _) = g.as_ref().expect("set");
        Ok(Renderer::new(device.clone(), queue.clone()))
    }

    /// 同じ形状を `instances` 個並べて描き、GPU が終わるまでの 1 枚ごとの時間 (ms) を返す。
    pub fn benchmark(
        &self,
        model: &kai_core::geom::Model,
        instances: usize,
        size: [u32; 2],
        frames: usize,
    ) -> Result<(crate::Stats, Vec<f64>)> {
        self.adapter()?;
        let g = self.0.lock().unwrap();
        let (device, queue, _) = g.as_ref().expect("set");
        let mut r = Renderer::new(device.clone(), queue.clone());
        r.resize(size);
        let b = model_bounds(model, glam::Mat4::IDENTITY);
        let step = b.map_or(1.0, |b| b.size()[0] * 1.1);
        let side = (instances as f32).sqrt().ceil() as usize;
        let worlds: Vec<_> = (0..instances)
            .map(|i| glam::Mat4::from_translation(glam::Vec3::new((i % side) as f32, 0.0, (i / side) as f32) * step))
            .collect();
        let mut camera = Camera::default();
        if let Some(b) = worlds.iter().filter_map(|w| model_bounds(model, *w)).reduce(|a, b| Bounds::union(Some(a), b)) {
            camera.fit(&b, size[0] as f32 / size[1] as f32);
        }
        let mut ms = Vec::new();
        let bounds: Vec<_> = worlds.iter().map(|w| model_bounds(model, *w)).collect();
        let scene = || Scene {
            items: worlds
                .iter()
                .zip(&bounds)
                .map(|(w, b)| Item { key: "bench", model, world: *w, material: None, selected: false, ghost: false, bounds: *b })
                .collect(),
            camera,
            wireframe: false,
            grid: true,
        };
        // 1 枚ごとに画素を 1 つ読み戻す。GPU が描き終えないと値が届かないので、待ち漏れが起きない
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        for i in 0..frames + 5 {
            let t = std::time::Instant::now();
            r.render(&scene());
            let mut enc = device.create_command_encoder(&Default::default());
            enc.copy_texture_to_buffer(
                r.output_texture().as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buf,
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: None },
                },
                wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            );
            queue.submit([enc.finish()]);
            buf.map_async(wgpu::MapMode::Read, .., |_| {});
            device
                .poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(20)) })
                .map_err(gpu_error)?;
            drop(buf.get_mapped_range(..).map_err(gpu_error)?);
            buf.unmap();
            // 最初の数枚は転送と準備を含むので数えない
            if i >= 5 {
                ms.push(t.elapsed().as_secs_f64() * 1000.0);
            }
        }
        ms.sort_by(f64::total_cmp);
        Ok((r.stats, ms))
    }

    /// RGBA8 の画素。
    pub fn pixels(&self, req: &PreviewRequest) -> Result<Vec<u8>> {
        self.adapter()?;
        let g = self.0.lock().unwrap();
        let (device, queue, _) = g.as_ref().expect("set");
        let mut r = Renderer::new(device.clone(), queue.clone());
        r.resize([req.width, req.height]);
        let mut all: Option<Bounds> = None;
        // 同じ形状を何度置いても、GPU に送るのは 1 度だけ
        let keys: Vec<String> = req.items.iter().map(|i| format!("{:p}", std::sync::Arc::as_ptr(&i.model))).collect();
        let items = req
            .items
            .iter()
            .zip(&keys)
            .map(|(i, key)| {
                let bounds = model_bounds(&i.model, i.world);
                if let Some(b) = bounds {
                    all = Some(Bounds::union(all, b));
                }
                Item { key, model: &i.model, world: i.world, material: i.material.as_ref(), selected: false, ghost: false, bounds }
            })
            .collect();
        let mut camera = Camera { yaw: req.yaw_deg.to_radians(), pitch: req.pitch_deg.to_radians(), ..Default::default() };
        if let Some(b) = all {
            camera.fit(&b, req.width as f32 / req.height as f32);
        }
        let problems = r.render(&Scene { items, camera, wireframe: req.wireframe, grid: true });
        if let Some(p) = problems.into_iter().next() {
            return Err(KaiError::new("limit_exceeded", p));
        }
        read(device, queue, r.output_texture(), [req.width, req.height], 4)
    }

    /// 世界を 1 枚描く。
    pub fn world(&self, req: &WorldRequest) -> Result<Drawn> {
        self.adapter()?;
        let g = self.0.lock().unwrap();
        let (device, queue, _) = g.as_ref().expect("set");
        let mut r = Renderer::new(device.clone(), queue.clone());
        r.resize([req.width, req.height]);
        let scene = WorldScene { frame: req.frame, view: req.view, quality: req.quality };
        let size = [req.width, req.height];
        let (problems, linear) = if req.linear {
            let (p, t) = r.render_world_linear(&scene);
            let raw = read(device, queue, &t, size, 16)?;
            let px = raw
                .as_chunks::<16>()
                .0
                .iter()
                .map(|p| std::array::from_fn(|k| f32::from_le_bytes(p[k * 4..k * 4 + 4].try_into().expect("4"))))
                .collect();
            (p, Some(px))
        } else {
            (r.render_world(&scene), None)
        };
        Ok((read(device, queue, r.output_texture(), size, 4)?, linear, r.stats, problems))
    }

    /// 世界を続けて描いて測る。視点は少しずつ回す。
    pub fn benchmark_world(&self, req: &WorldRequest, frames: usize) -> Result<WorldTimes> {
        self.adapter()?;
        let g = self.0.lock().unwrap();
        let (device, queue, _) = g.as_ref().expect("set");
        let mut r = Renderer::new(device.clone(), queue.clone());
        r.resize([req.width, req.height]);
        let mut out = Vec::new();
        let mut problems = Vec::new();
        // 映り込みの写しは普段は撮り直さないので、別に測る
        let mut made = Vec::new();
        let mut open = Vec::new();
        for _ in 0..6 {
            r.forget_reflections();
            r.render_world(&WorldScene { frame: req.frame, view: req.view, quality: req.quality });
            read(device, queue, r.output_texture(), [1, 1], 4)?;
            let t = r.world_gpu_ms().unwrap_or([f64::NAN; 3]);
            made.push(t[1] / f64::from(r.stats.reflections_made.max(1)));
            open.push(t[2]);
        }
        made.remove(0);
        let reflections = r.stats.reflections;
        made.sort_by(f64::total_cmp);
        open.remove(0);
        open.sort_by(f64::total_cmp);
        for i in 0..frames + 5 {
            let mut view = req.view;
            view.pose *= glam::Mat4::from_rotation_y((i as f32 * 0.7).to_radians());
            let t = std::time::Instant::now();
            problems = r.render_world(&WorldScene { frame: req.frame, view, quality: req.quality });
            let cpu = t.elapsed().as_secs_f64() * 1000.0;
            read(device, queue, r.output_texture(), [1, 1], 4)?;
            let all = t.elapsed().as_secs_f64() * 1000.0;
            // 最初の数枚は転送と準備を含むので数えない
            if i >= 5 {
                out.push([cpu, r.world_gpu_ms().map_or(f64::NAN, |t| t[0]), all]);
            }
        }
        Ok(WorldTimes {
            stats: crate::Stats { reflections, ..r.stats },
            frames: out,
            reflection_ms: made[made.len() / 2],
            open_ms: open[open.len() / 2],
            problems,
        })
    }
}

/// テクスチャの左上から `size` の画素を読み戻す。GPU が描き終えるまで待つ。
fn read(device: &wgpu::Device, queue: &wgpu::Queue, t: &wgpu::Texture, size: [u32; 2], texel: u32) -> Result<Vec<u8>> {
    let row = (size[0] * texel).next_multiple_of(256);
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row) * u64::from(size[1]),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        t.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
        },
        wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
    );
    queue.submit([enc.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buf.map_async(wgpu::MapMode::Read, .., move |r| {
        let _ = tx.send(r);
    });
    device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(60)) }).map_err(gpu_error)?;
    rx.recv().map_err(gpu_error)?.map_err(gpu_error)?;
    let data = buf.get_mapped_range(..).map_err(gpu_error)?;
    Ok(data.chunks(row as usize).flat_map(|r| r[..(size[0] * texel) as usize].iter().copied()).collect())
}

fn png(width: u32, height: u32, px: Vec<u8>) -> Result<Vec<u8>> {
    let img = image::RgbaImage::from_raw(width, height, px).ok_or_else(|| gpu_error("画像の大きさが合いません"))?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).map_err(gpu_error)?;
    Ok(out.into_inner())
}

/// 縁を `cut` 画素ずつ落として JPEG にする。
fn jpeg(width: u32, height: u32, px: Vec<u8>, cut: u32) -> Result<Vec<u8>> {
    let img = image::RgbaImage::from_raw(width, height, px).ok_or_else(|| gpu_error("画像の大きさが合いません"))?;
    let img = image::imageops::crop_imm(&img, cut, cut, width - 2 * cut, height - 2 * cut).to_image();
    let mut out = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 86);
    image::DynamicImage::ImageRgba8(img).to_rgb8().write_with_encoder(encoder).map_err(gpu_error)?;
    Ok(out)
}

impl PreviewRenderer for Headless {
    fn shader(&self) -> &'static str {
        include_str!("shader.wgsl")
    }

    fn render(&self, req: &PreviewRequest) -> Result<Vec<u8>> {
        png(req.width, req.height, self.pixels(req)?)
    }

    fn four_views(&self, model: &kai_core::geom::Model, side: u32, angles: [[f32; 2]; 4], wireframe: bool) -> Result<Vec<u8>> {
        if !(128..=1024).contains(&side) {
            return Err(KaiError::invalid("四方向の画像サイズが不正です"));
        }
        let world = glam::Mat4::IDENTITY;
        let bounds = model_bounds(model, world).ok_or_else(|| KaiError::invalid("表示できる形がありません"))?;
        self.adapter()?;
        let g = self.0.lock().unwrap();
        let (device, queue, _) = g.as_ref().expect("set");
        let mut r = Renderer::new(device.clone(), queue.clone());
        r.resize([side, side]);
        let mut camera = Camera { ortho: true, ..Default::default() };
        camera.fit(&bounds, 1.0);
        let n = side as usize;
        let mut sheet = vec![0; n * n * 16];
        for (i, [yaw, pitch]) in angles.into_iter().enumerate() {
            camera.yaw = yaw.to_radians();
            camera.pitch = pitch.to_radians();
            let item = Item { key: "revision", model, world, material: None, selected: false, ghost: false, bounds: Some(bounds) };
            let problems = r.draw_model(&Scene { items: vec![item], camera, wireframe, grid: false }, false);
            if let Some(p) = problems.into_iter().next() {
                return Err(KaiError::new("limit_exceeded", p));
            }
            let pixels = read(device, queue, r.output_texture(), [side, side], 4)?;
            for (y, row) in pixels.chunks_exact(n * 4).enumerate() {
                let offset = ((i / 2 * n + y) * 2 * n + i % 2 * n) * 4;
                sheet[offset..offset + row.len()].copy_from_slice(row);
            }
        }
        png(2 * side, 2 * side, sheet)
    }

    fn panorama(&self, req: &PanoramaRequest) -> Result<Vec<Panorama>> {
        self.adapter()?;
        let g = self.0.lock().unwrap();
        let (device, queue, _) = g.as_ref().expect("set");
        // 形とテクスチャを送るのは 1 度だけにする
        let mut r = Renderer::new(device.clone(), queue.clone());
        let mut draw = |view: View, size: [u32; 2], cut: u32| {
            r.resize(size);
            match r.render_world(&WorldScene { frame: req.frame, view, quality: Quality::High }).into_iter().next() {
                Some(p) => Err(KaiError::new("limit_exceeded", p)),
                None => jpeg(size[0], size[1], read(device, queue, r.output_texture(), size, 4)?, cut),
            }
        };
        // 画面の中だけで決まる陰が、面の境目でずれないよう、外側も描いてから切り落とす
        let cut = req.size / 16;
        let wide = req.size + 2 * cut;
        let yfov = 2.0 * (wide as f32 / req.size as f32).atan();
        req.views
            .iter()
            .map(|v| {
                let flat = draw(*v, [1280, 960], 0)?;
                let faces = faces(v.pose).into_iter().map(|pose| draw(View { pose, yfov, ..*v }, [wide, wide], cut));
                Ok(Panorama { flat, faces: faces.collect::<Result<_>>()? })
            })
            .collect()
    }

    fn sequence(&self, s: Sequence) -> Result<()> {
        self.adapter()?;
        // 動画は長くかかるので、その間もほかの絵を描けるように、GPU の鍵は持ち続けない
        let (device, queue, _) = self.0.lock().unwrap().clone().expect("set");
        // 形とテクスチャを送るのは 1 度だけ。撮り直しは 1 枚ごとに全部終わらせる (`reflections_per_frame` の既定)
        let mut r = Renderer::new(device.clone(), queue.clone());
        r.resize(s.size);
        for i in 0..s.count {
            let (frame, view) = (s.next)(i)?;
            let problems = r.render_world(&WorldScene { frame: &frame, view, quality: s.quality });
            debug_assert_eq!((r.stats.reflections_waiting, r.stats.open_waiting), (0, 0));
            let px = read(&device, &queue, r.output_texture(), s.size, 4)?;
            (s.done)(i, Shot { png: png(s.size[0], s.size[1], px)?, problems })?;
        }
        Ok(())
    }

    fn render_world(&self, req: &WorldRequest) -> Result<WorldImage> {
        let start = std::time::Instant::now();
        let (px, linear, s, problems) = self.world(req)?;
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        Ok(WorldImage {
            png: png(req.width, req.height, px)?,
            linear,
            // 形状の転送を含む 1 枚きりの時間なので、FPS の目安にはならない
            stats: serde_json::json!({"triangles": s.triangles, "draws": s.draws, "instances": s.instances, "visible_instances": s.visible, "gpu_model_bytes": s.geometry_bytes, "lamp_shadow_bytes": s.lamp_bytes, "lamp_shadow_updates": s.lamp_updates, "first_frame_ms": ms.round()}),
            problems,
        })
    }
}
