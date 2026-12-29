//! 界の Application Service。UI・CLI・MCP はここだけを通して作品を読み書きする (INV-009)。

pub mod aero;
pub mod asks;
pub mod blender;
pub mod connect;
pub mod detail;
pub mod error;
pub mod finals;
pub mod history;
pub mod job;
pub mod library;
pub mod model;
pub mod motion;
pub mod movie;
pub mod paths;
pub mod process;
pub mod relay;
pub mod relocate;
pub mod review;
pub mod service;
pub mod solidcraft;
pub mod store;
pub mod time;
pub mod tools;
pub mod unreal;
pub mod window;
pub mod world;
mod world_tools;

pub use error::{KaiError, Result};
pub use kai_geom as geom;
pub use service::{Kai, PreviewRenderer, PreviewRequest};
pub use store::{Edit, Store};

/// 画面に出す版。インストーラーを作るときだけ、コミットの番号が付く。
pub fn version() -> String {
    format!("{} ({})", env!("CARGO_PKG_VERSION"), option_env!("KAI_BUILD").unwrap_or("開発中"))
}
