//! 保存する形 (docs/contracts/CONTRACTS.md §3)。

use kai_geom::{Check, CheckStatus, Keyframe, Material, Measurement, Primitive, Transform};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const FORMAT: &str = "kai.project";
/// 読める最も新しい形式。
pub const FORMAT_VERSION: u32 = 4;
pub const EASE_VERSION: u32 = 3;
/// 世界か、形式 1 で表せないモデルのある作品の形式。
pub const WORLD_VERSION: u32 = 2;
/// 世界も自然物も無い作品の形式。古い界でも開けるように、必要になるまでこのまま書く。
pub const BASE_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectFile {
    pub format: String,
    pub format_version: u32,
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub units: String,
    pub axes: String,
    /// 造形を変えるたびに必ず増える。Undo でも増える。世界の編集では増えず、世界ごとの世代が増える。
    pub generation: u64,
    pub head: HeadRef,
    #[serde(default)]
    pub redo: Vec<HeadRef>,
    #[serde(default)]
    pub applied: Vec<Applied>,
    /// 形式 2
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worlds: Vec<WorldRef>,
}

/// 世界の今の版を指すポインタ。造形のシーンとは別に進む。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldRef {
    pub id: String,
    /// この世界への書き込みのたびに増える。Undo でも増える
    pub generation: u64,
    pub head: HeadRef,
    #[serde(default)]
    pub redo: Vec<HeadRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeadRef {
    pub seq: u64,
    pub sha256: String,
}

/// 適用済みの依頼 (INV-004)。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Applied {
    pub request_id: String,
    pub payload_sha256: String,
    pub result: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneState {
    pub seq: u64,
    pub parent: Option<HeadRef>,
    pub created_at: String,
    /// ui / mcp / cli / job
    pub origin: String,
    pub label: String,
    pub assets: Vec<Asset>,
    pub nodes: Vec<Node>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub id: String,
    pub name: String,
    /// いま使っているリビジョン
    pub current: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    /// None はまとめるためだけの空のノード
    pub asset: Option<String>,
    /// 世界では必ず入り、版を固定する (INV-013)。造形では無く、モデルの今の版を追う
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    pub transform: Transform,
    /// 置いた場所だけで材質を差し替える
    pub material: Option<Material>,
    /// 同じ名前の材質だけを差し替える
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub materials: Vec<Material>,
    pub visible: bool,
    #[serde(default)]
    pub keyframes: Vec<Keyframe>,
}

/// ファイルの役割。編集できる原本と、そこから作ったものを混同しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    /// 編集できる制作元 (.blend、CAD のパラメトリックな原本など)
    Source,
    /// 厳密なソリッド形状 (STEP など)
    Solid,
    /// 画面表示と交換のためのメッシュ (GLB)
    Display,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RevisionFile {
    pub role: FileRole,
    pub name: String,
    pub sha256: String,
    pub bytes: u64,
}

/// 界の基本形状の生成パラメーター。これ自体が原本になる。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    pub primitive: Primitive,
    pub material: Material,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Provenance {
    /// kai / blender / import / solidcraft ...
    pub engine: String,
    pub engine_version: String,
    /// 人や AI が書いた制作の意図。推測で埋めない。
    pub prompt: Option<String>,
    pub params: Value,
    pub job_id: Option<String>,
    pub original_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Revision {
    pub id: String,
    pub asset_id: String,
    pub number: u32,
    pub parent: Option<String>,
    pub created_at: String,
    pub note: String,
    pub provenance: Provenance,
    pub recipe: Option<Recipe>,
    pub files: Vec<RevisionFile>,
    pub measurement: Measurement,
    /// CAD が厳密なソリッドから求めた値。メッシュの近似を含まない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solid: Option<SolidMeasurement>,
    pub checks: Vec<Check>,
    pub status: CheckStatus,
    pub warnings: Vec<String>,
}

/// ソリッドの厳密な計測。単位は m、軸は界と同じ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolidMeasurement {
    pub size: [f64; 3],
    pub volume: f64,
    pub area: f64,
    pub faces: u64,
    pub edges: u64,
}

impl Revision {
    pub fn file(&self, role: FileRole) -> Option<&RevisionFile> {
        self.files.iter().find(|f| f.role == role)
    }
}
