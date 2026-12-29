use crate::Textures;
use glam::{Mat3, Mat4, Vec3};
use serde::{Deserialize, Serialize};

/// 三角形リストのメッシュ。面は表から見て反時計回り。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// 2 組目の UV。無ければ空
    pub uvs1: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// 法線が無いとき、面積で重み付けした頂点法線を作る。
    pub fn compute_normals(&mut self) {
        let mut acc = vec![Vec3::ZERO; self.positions.len()];
        for t in self.indices.as_chunks::<3>().0 {
            let idx = [t[0] as usize, t[1] as usize, t[2] as usize];
            if idx.iter().any(|i| *i >= self.positions.len()) {
                continue;
            }
            let [a, b, c] = idx.map(|i| Vec3::from(self.positions[i]));
            let n = (b - a).cross(c - a);
            for i in idx {
                acc[i] += n;
            }
        }
        self.normals = acc.into_iter().map(|n| n.try_normalize().unwrap_or(Vec3::Y).to_array()).collect();
    }

    pub fn transformed(&self, m: Mat4) -> Mesh {
        let normal = Mat3::from_mat4(m).inverse().transpose();
        let mut indices = self.indices.clone();
        // 鏡像の変換では面の向きを戻す
        if Mat3::from_mat4(m).determinant() < 0.0 {
            for t in indices.as_chunks_mut::<3>().0 {
                t.swap(1, 2);
            }
        }
        Mesh {
            positions: self.positions.iter().map(|p| m.transform_point3(Vec3::from(*p)).to_array()).collect(),
            normals: self.normals.iter().map(|n| (normal * Vec3::from(*n)).try_normalize().unwrap_or(Vec3::Y).to_array()).collect(),
            uvs: self.uvs.clone(),
            uvs1: self.uvs1.clone(),
            indices,
        }
    }
}

/// metallic-roughness の係数。色は線形 RGB。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    #[serde(default = "default_name")]
    pub name: String,
    #[serde(default = "default_color")]
    pub base_color: [f32; 4],
    #[serde(default)]
    pub metallic: f32,
    #[serde(default = "default_roughness")]
    pub roughness: f32,
    #[serde(default)]
    pub emissive: [f32; 3],
    #[serde(default)]
    pub double_sided: bool,
    /// 透け方。base_color の 4 つ目 (とテクスチャの A) の使い方を決める
    #[serde(default, skip_serializing_if = "AlphaMode::is_opaque")]
    pub alpha_mode: AlphaMode,
    /// 塗装の上の透明な層 (0〜1)。屈折率 1.5
    #[serde(default, skip_serializing_if = "is_zero")]
    pub clearcoat: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub clearcoat_roughness: f32,
    /// 任意の GLB 拡張。元の GLB が保持し、作品 JSON や上書き用の材質には加えない。
    #[serde(skip)]
    pub transmission: Option<f32>,
    #[serde(skip)]
    pub ior: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlphaMode {
    #[default]
    Opaque,
    /// 0.5 未満を切り抜く
    Mask,
    /// 奥のものと混ぜる。屈折はしない
    Blend,
}
impl AlphaMode {
    fn is_opaque(&self) -> bool {
        *self == Self::Opaque
    }
}
fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

fn default_name() -> String {
    "標準".into()
}
fn default_color() -> [f32; 4] {
    [0.6, 0.6, 0.6, 1.0]
}
fn default_roughness() -> f32 {
    0.5
}

impl Default for Material {
    fn default() -> Self {
        Self {
            name: default_name(),
            base_color: default_color(),
            metallic: 0.0,
            roughness: default_roughness(),
            emissive: [0.0; 3],
            double_sided: false,
            alpha_mode: AlphaMode::Opaque,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            transmission: None,
            ior: None,
        }
    }
}

impl Material {
    /// 表示だけで使う透過の近似。OPAQUE のテクスチャの A は無視する。
    pub fn world_opacity(&self) -> Option<f32> {
        self.transmission.filter(|t| self.alpha_mode == AlphaMode::Opaque && *t > 0.0).map(|t| 1.0 - 0.82 * t)
    }

    /// 造形とレビューの WGSL に渡す近似アルファと透過係数。両方 0 なら従来の不透明描画。
    pub fn preview_glass(&self) -> Option<[f32; 2]> {
        Some([self.world_opacity()?, self.transmission?])
    }

    pub fn world_alpha_mode(&self) -> AlphaMode {
        if self.world_opacity().is_some() { AlphaMode::Blend } else { self.alpha_mode }
    }

    pub(crate) fn check_optics(&self) -> Result<(), crate::GeomError> {
        if self.transmission.is_some_and(|t| !(0.0..=1.0).contains(&t)) || self.ior.is_some_and(|v| !v.is_finite() || (v != 0.0 && v < 1.0))
        {
            return Err(crate::GeomError::new("invalid_argument", "透過は 0〜1、屈折率は 0 または 1 以上です"));
        }
        Ok(())
    }

    pub fn check(&self) -> Result<(), crate::GeomError> {
        self.check_optics()?;
        let unit = |v: f32| (0.0..=1.0).contains(&v);
        if !self.base_color.iter().all(|v| unit(*v))
            || ![self.metallic, self.roughness, self.clearcoat, self.clearcoat_roughness].into_iter().all(unit)
        {
            return Err(crate::GeomError::new("invalid_argument", "材質の色・金属・粗さ・クリアコートは 0〜1 で指定してください"));
        }
        if !self.emissive.iter().all(|v| v.is_finite() && (0.0..=1000.0).contains(v)) {
            return Err(crate::GeomError::new("invalid_argument", "発光は 0〜1000 で指定してください"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub name: String,
    /// 元ファイルでの親の名前 (階層の確認用)
    pub parent: Option<String>,
    /// 材質ごとに分けて読んだときの、分ける前の物体の名前
    pub object: Option<String>,
    pub mesh: Mesh,
    pub material: Material,
    pub textures: Textures,
}

impl Part {
    /// 元ファイルでの物体の名前。Blender の部品を直すときに使う。
    pub fn object_name(&self) -> &str {
        self.object.as_deref().unwrap_or(&self.name)
    }
}

/// 1 つのリビジョンの形状。部品の座標はモデルの原点を基準に焼き込み済み。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Model {
    pub parts: Vec<Part>,
    /// 読み込みで失われた情報など
    pub warnings: Vec<String>,
}
