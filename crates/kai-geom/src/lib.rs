//! 界の形状エンジン。ファイル・プロセス・GPU を知らない純粋な計算だけを置く (ADR 0002)。
//! 座標は右手系・Y が上・メートル (docs/contracts/CONTRACTS.md §1)。

pub mod anim;
pub mod ballistic;
pub mod clips;
pub mod compare;
pub mod detail;
pub mod flow;
pub mod glb;
pub mod impact;
pub mod loft;
pub mod measure;
pub mod mesh;
pub mod nature;
pub mod noise;
pub mod pick;
pub mod primitive;
pub mod scatter;
pub mod sky;
pub mod terrain;
pub mod texture;
pub mod transform;

pub use anim::{Ease, Keyframe, sample};
pub use loft::Loft;
pub use measure::{Bounds, Check, CheckStatus, Measurement, measure, overall, validate};
pub use mesh::{AlphaMode, Material, Mesh, Model, Part};
pub use primitive::Primitive;
pub use texture::{Image, Texture, Textures};
pub use transform::Transform;

/// 形状処理の失敗。`code` は API でそのまま返す安定した名前。
#[derive(Debug, Clone, PartialEq)]
pub struct GeomError {
    pub code: &'static str,
    pub message: String,
}

impl GeomError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl std::fmt::Display for GeomError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for GeomError {}
