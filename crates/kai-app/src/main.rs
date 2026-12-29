#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! 界の画面。作品の読み書きはすべて kai-core の Application Service に頼む (INV-009)。

mod app;
mod commands;
mod history;
mod home;
mod motion;
mod movie;
mod panels;
mod phone;
mod production;
mod settings;
mod takeover;
#[cfg(test)]
mod ui_test;
mod viewport;
mod watch;
mod world;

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
    let kai =
        kai_net::attach(Kai::new(workspace, "ui").with_renderer(renderer).with_flow(Arc::new(kai_flow::GpuFlow(kai_render::shared_gpu))));

    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("界 - kai -")
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("同梱のアイコン"))
            .with_inner_size([1480.0, 900.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    use_gpu(&mut options.wgpu_options.wgpu_setup);
    eframe::run_native("kai", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, kai, project)?))))
}

/// 高性能な GPU を、その装置の上限まで使う。
fn use_gpu(setup: &mut eframe::egui_wgpu::WgpuSetup) {
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(c) = setup {
        c.power_preference = eframe::wgpu::PowerPreference::HighPerformance;
        c.device_descriptor = Arc::new(|adapter| eframe::wgpu::DeviceDescriptor {
            label: Some("kai"),
            required_limits: adapter.limits(),
            ..Default::default()
        });
    }
}
