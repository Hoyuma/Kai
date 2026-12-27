#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! 界の画面。作品の読み書きはすべて kai-core の Application Service に頼む (INV-009)。

mod app;
mod panels;
mod viewport;
mod watch;

use eframe::egui;
use kai_core::service::default_workspace;
use kai_core::{Kai, PreviewRenderer};
use std::sync::Arc;

fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1).peekable();
    let mut workspace = default_workspace();
    let mut project = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--workspace" => workspace = args.next().map(Into::into).unwrap_or(workspace),
            _ => project = Some(std::path::PathBuf::from(a)),
        }
    }
    let workspace = std::path::absolute(&workspace).unwrap_or(workspace);
    let renderer: Arc<dyn PreviewRenderer> = Arc::new(kai_render::Headless::default());
    let kai = Kai::new(workspace, "ui").with_renderer(renderer);

    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("界 - kai -")
            .with_inner_size([1480.0, 900.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(c) = &mut options.wgpu_options.wgpu_setup {
        c.power_preference = eframe::wgpu::PowerPreference::HighPerformance;
        c.device_descriptor = Arc::new(|adapter| eframe::wgpu::DeviceDescriptor {
            label: Some("kai"),
            required_limits: adapter.limits(),
            ..Default::default()
        });
    }
    eframe::run_native("kai", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, kai, project)?))))
}
