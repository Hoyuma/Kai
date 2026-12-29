//! テクスチャ。画素は展開済みで持ち、GPU も Blender も知らない。

use crate::GeomError;
use std::io::Cursor;
use std::sync::Arc;

pub const MAX_SIDE: u32 = 8192;
/// 1 つのモデルで展開してよい合計
pub const MAX_PIXEL_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// RGBA8。sRGB か線形かは、使う場所が決める
    pub rgba: Vec<u8>,
    /// 元のファイルの中身 (種類, バイト列)。書き出すときに劣化させない
    pub encoded: Option<(&'static str, Vec<u8>)>,
}

impl Image {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        debug_assert_eq!(rgba.len(), (width * height * 4) as usize);
        Self { width, height, rgba, encoded: None }
    }

    /// 展開する前に大きさを確かめる。`left` は、まだ展開してよいバイト数。
    pub fn decode(bytes: &[u8], left: u64) -> Result<Self, GeomError> {
        let bad = |m: String| GeomError::new("invalid_file", m);
        let mime = match image::guess_format(bytes) {
            Ok(image::ImageFormat::Png) => "image/png",
            Ok(image::ImageFormat::Jpeg) => "image/jpeg",
            _ => return Err(GeomError::new("unsupported", "PNG と JPEG 以外の画像には未対応です")),
        };
        let reader = || image::ImageReader::new(Cursor::new(bytes)).with_guessed_format();
        let (w, h) =
            reader().map_err(|e| bad(e.to_string()))?.into_dimensions().map_err(|e| bad(format!("画像の大きさを読めません: {e}")))?;
        if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || u64::from(w) * u64::from(h) * 4 > left {
            return Err(GeomError::new("limit_exceeded", format!("画像が大きすぎます ({w} × {h})")));
        }
        let mut r = reader().map_err(|e| bad(e.to_string()))?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_SIDE);
        limits.max_image_height = Some(MAX_SIDE);
        limits.max_alloc = Some(MAX_PIXEL_BYTES * 2);
        r.limits(limits);
        let rgba = r.decode().map_err(|e| bad(format!("画像を展開できません: {e}")))?.into_rgba8().into_raw();
        Ok(Self { width: w, height: h, rgba, encoded: Some((mime, bytes.to_vec())) })
    }

    /// 16 bit/チャンネルの撮影試料を、RGBA8 を介さずに符号化する。
    pub fn rgb16_png(width: u32, height: u32, samples: &[u16]) -> Result<Vec<u8>, GeomError> {
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE || samples.len() != width as usize * height as usize * 3 {
            return Err(GeomError::new("invalid_argument", "RGB16 の寸法と標本数を確認してください"));
        }
        let bytes: Vec<_> = samples.iter().flat_map(|v| v.to_ne_bytes()).collect();
        let mut out = Cursor::new(Vec::new());
        image::write_buffer_with_format(&mut out, &bytes, width, height, image::ExtendedColorType::Rgb16, image::ImageFormat::Png)
            .map_err(|e| GeomError::new("internal", e.to_string()))?;
        Ok(out.into_inner())
    }

    pub fn encode(&self) -> Result<(&'static str, Vec<u8>), GeomError> {
        if let Some((m, b)) = &self.encoded {
            return Ok((m, b.clone()));
        }
        let mut out = Cursor::new(Vec::new());
        image::write_buffer_with_format(
            &mut out,
            &self.rgba,
            self.width,
            self.height,
            image::ExtendedColorType::Rgba8,
            image::ImageFormat::Png,
        )
        .map_err(|e| GeomError::new("internal", e.to_string()))?;
        Ok(("image/png", out.into_inner()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Wrap {
    #[default]
    Repeat,
    Clamp,
    Mirror,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Texture {
    pub image: Arc<Image>,
    /// UV1 を使うか (使わなければ UV0)
    pub uv1: bool,
    pub wrap: [Wrap; 2],
    /// 法線の強さ、または occlusion の効き
    pub strength: f32,
}

impl Texture {
    pub fn new(image: Arc<Image>) -> Self {
        Self { image, uv1: false, wrap: [Wrap::Repeat; 2], strength: 1.0 }
    }
    pub fn clamped(image: Arc<Image>) -> Self {
        Self { wrap: [Wrap::Clamp; 2], ..Self::new(image) }
    }
}

/// glTF 2.0 と同じ役割。係数と掛け合わせる。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Textures {
    /// sRGB
    pub base_color: Option<Texture>,
    /// 線形。G が粗さ、B が金属
    pub metallic_roughness: Option<Texture>,
    /// 線形。接空間、+Y は画像の上
    pub normal: Option<Texture>,
    /// 線形。R
    pub occlusion: Option<Texture>,
    /// sRGB
    pub emissive: Option<Texture>,
}

impl Textures {
    pub fn all(&self) -> [&Option<Texture>; 5] {
        [&self.base_color, &self.metallic_roughness, &self.normal, &self.occlusion, &self.emissive]
    }
    pub fn is_empty(&self) -> bool {
        self.all().iter().all(|t| t.is_none())
    }
}

pub fn srgb_encode(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}
pub fn srgb_decode(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
/// 線形の色を sRGB の 8 ビットにする。
pub fn srgb8(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| (srgb_encode(v) * 255.0 + 0.5) as u8)
}

/// 行ごとに分けて、使えるだけのスレッドで埋める。結果は順番に依らない。
pub(crate) fn fill_rows<T: Send>(data: &mut [T], row: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let rows = data.len() / row.max(1);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(rows.max(1));
    let per = rows.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (k, block) in data.chunks_mut(per * row).enumerate() {
            let f = &f;
            s.spawn(move || {
                for (i, line) in block.chunks_mut(row).enumerate() {
                    f(k * per + i, line);
                }
            });
        }
    });
}
