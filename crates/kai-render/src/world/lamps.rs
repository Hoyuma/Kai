//! 点光源とスポット光の深度。光源の位置から見た遮蔽はカメラに依存しない (ADR 0026)。
use super::*;
use kai_core::world::SHADOW_LIGHTS;

pub(super) fn slots(frame: &Frame) -> impl Iterator<Item = Option<usize>> + '_ {
    let mut free = 0..SHADOW_LIGHTS;
    frame.lights.iter().map(move |l| if l.power_w > 0.0 && l.color.iter().any(|c| *c > 0.0) { free.next() } else { None })
}

pub(super) struct Maps {
    pub(super) cubes: wgpu::TextureView,
    faces: Vec<wgpu::TextureView>,
    made: Vec<Option<u64>>,
    side: u32,
}

impl Maps {
    pub(super) fn new(device: &wgpu::Device, side: u32, count: usize) -> Self {
        // 灯が無いときも、バインドに使える最小の立方体を置く。
        let layers = count.max(1) as u32 * 6;
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lamp shadows"),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: layers },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let cubes = depth
            .create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::CubeArray), ..Default::default() });
        let faces = (0..layers)
            .map(|k| {
                depth.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: k,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        Self { cubes, faces, made: vec![None; count], side }
    }
}

impl Renderer {
    pub(super) fn update_lamps(&mut self, w: &mut World, frame: &Frame, ready: &[bool], side: u32) {
        let count = slots(frame).flatten().count();
        let side = if count == 0 { 1 } else { side };
        if (w.lamps.side, w.lamps.made.len()) != (side, count) {
            w.lamps = Maps::new(&self.device, side, count);
        }
        self.stats.lamp_bytes = u64::from(side).pow(2) * w.lamps.faces.len() as u64 * 4;
        // 既存のフレーム uniform で使わない太陽の欄。灯は独自の透視投影を使う。
        let unused = cascades_around(Vec3::ZERO, 1.0, Vec3::Y, side);
        for (l, slot) in frame.lights.iter().zip(slots(frame)) {
            let Some(slot) = slot else { continue };
            let mut hash = DefaultHasher::new();
            (w.content, ready, l.location.map(f32::to_bits)).hash(&mut hash);
            let key = Some(hash.finish());
            if w.lamps.made[slot] == key {
                continue;
            }
            for (face, (forward, up)) in near::FACES.into_iter().enumerate() {
                // 右手系のカメラで立方体の向きに合わせる。参照側も同じ Z 反転。
                let flip = Vec3::new(1.0, 1.0, -1.0);
                let eye = Eye::face(l.location.into(), (forward * flip, up * flip), side);
                let picked = self.pick(
                    w,
                    frame,
                    ready,
                    &Choice { eye: &eye, casts: &unused, what: What::Lamp, shadows: false, hidden: None, slots: HashMap::new() },
                );
                self.send_draws(w, &picked.visible, &picked.materials);
                self.send_frame(w, frame, &eye, &unused, false, false);
                let mut enc = self.device.create_command_encoder(&Default::default());
                {
                    let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("lamp face"),
                        depth_stencil_attachment: depth_to(&w.lamps.faces[slot * 6 + face], 1.0, wgpu::StoreOp::Store),
                        ..Default::default()
                    });
                    pass.set_bind_group(0, w.frame_bind.as_ref().expect("bound"), &[]);
                    pass.set_bind_group(2, &w.cascade_bind, &[0]);
                    self.stats.submitted +=
                        self.run(Shot { w, frame, picked: &picked }, &mut pass, &picked.main, [&w.lamp, &w.lamp_mask, &w.lamp]);
                    self.stats.draws += picked.main.len() as u32;
                }
                self.queue.submit([enc.finish()]);
            }
            w.lamps.made[slot] = key;
            self.stats.lamp_updates += 1;
        }
    }
}
