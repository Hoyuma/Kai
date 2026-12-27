use serde::{Deserialize, Serialize};

pub type Result<T> = std::result::Result<T, KaiError>;

/// API の失敗。`code` は安定した名前で、AI と画面が判断に使う。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KaiError {
    pub code: String,
    pub message: String,
}

impl KaiError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into() }
    }
    pub fn not_found(m: impl Into<String>) -> Self {
        Self::new("not_found", m)
    }
    pub fn invalid(m: impl Into<String>) -> Self {
        Self::new("invalid_argument", m)
    }
    pub fn denied(m: impl Into<String>) -> Self {
        Self::new("path_denied", m)
    }
    pub fn conflict(m: impl Into<String>) -> Self {
        Self::new("conflict", m)
    }
    pub fn corrupt(m: impl Into<String>) -> Self {
        Self::new("corrupt", m)
    }
}

impl std::fmt::Display for KaiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}
impl std::error::Error for KaiError {}

impl From<std::io::Error> for KaiError {
    fn from(e: std::io::Error) -> Self {
        Self::new("io", format!("ファイル操作に失敗しました: {e}"))
    }
}
impl From<kai_geom::GeomError> for KaiError {
    fn from(e: kai_geom::GeomError) -> Self {
        Self::new(e.code, e.message)
    }
}
