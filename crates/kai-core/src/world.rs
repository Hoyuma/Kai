//! 世界: 版を固定した配置と、地形・空・光・カメラ (ADR 0012〜0014)。

use crate::job::{Job, Owner};
use crate::model::*;
use crate::service::{Created, Incoming, JobOptions, Kai, RENDER_TIMEOUT, from_params, visible_nodes, world_matrices, world_matrix};
use crate::store::{Edit, Store, new_id, sha256};
use crate::{KaiError, Result, blender};
use glam::{Mat4, Quat, Vec3};
use kai_geom::glb::{ExportCamera, ExportNode};
use kai_geom::scatter::Rules;
use kai_geom::sky::{EnvMap, Lighting, Sky, Sun, sun_at};
use kai_geom::terrain::{Ground, HeightMap, Relief, Road, Terrain};
use kai_geom::{Bounds, Check, Ease, Keyframe, Material, Model, Transform, compare, glb, sample};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::any::Any;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

mod conditions;
pub use conditions::{Role, Usage, Weather};
mod lens;
pub use lens::CineLens;
mod planning;
pub use planning::{FocusRack, ShotEstimate, ShotPlan};

pub const MAX_WORLDS: usize = 64;
pub const MAX_NODES: usize = 5000;
pub const MAX_INSTANCES: usize = 50_000;
pub const MAX_OPS: usize = 200;
const MAX_ROADS: usize = 16;
const MAX_LIGHTS: usize = 64;
/// 表示順で、光を出している灯のうち影を持つ数 (契約 §21)。
pub const SHADOW_LIGHTS: usize = 8;
const MAX_CAMERAS: usize = 64;
const MAX_HDRI: u32 = 8192;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldState {
    pub seq: u64,
    pub parent: Option<HeadRef>,
    pub created_at: String,
    pub origin: String,
    pub label: String,
    pub name: String,
    pub environment: Environment,
    #[serde(default)]
    pub terrain: Option<Terrain>,
    #[serde(default)]
    pub roads: Vec<RoadItem>,
    #[serde(default)]
    pub scatters: Vec<ScatterItem>,
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub lights: Vec<Light>,
    #[serde(default)]
    pub cameras: Vec<ShotCamera>,
    #[serde(default)]
    pub active_camera: Option<String>,
    #[serde(default, skip_serializing_if = "Weather::is_default")]
    pub weather: Weather,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub usage: std::collections::BTreeMap<String, Usage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub impacts: Vec<crate::motion::BakedImpact>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub bodies: std::collections::BTreeMap<String, crate::motion::BodyRecord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoadItem {
    pub id: String,
    pub name: String,
    pub road: Road,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScatterItem {
    pub id: String,
    pub name: String,
    pub asset_id: String,
    pub revision_id: String,
    pub visible: bool,
    pub rules: Rules,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Environment {
    pub sun_elevation_deg: f32,
    /// 0 が +Z (南)、90 が +X (東)
    pub sun_azimuth_deg: f32,
    /// 入っていれば、太陽の向きはここから決まる
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<SunTime>,
    pub sun_intensity: f32,
    pub sky_intensity: f32,
    pub aerosol: f32,
    pub altitude_m: f32,
    /// 地平線の下に広がる地面の反射率
    pub ground_albedo: [f32; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hdri: Option<Hdri>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub haze: Option<Haze>,
    pub exposure_ev: f32,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            sun_elevation_deg: 35.0,
            sun_azimuth_deg: 40.0,
            time: None,
            sun_intensity: 1.0,
            sky_intensity: 1.0,
            aerosol: 1.0,
            altitude_m: 0.0,
            ground_albedo: [0.3; 3],
            hdri: None,
            haze: None,
            exposure_ev: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SunTime {
    pub latitude_deg: f32,
    pub day_of_year: u32,
    /// 太陽時。12 が南中
    pub hour: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hdri {
    pub resource: String,
    pub mode: HdriMode,
    #[serde(default)]
    pub rotation_deg: f32,
    #[serde(default = "one")]
    pub intensity: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HdriMode {
    /// 環境光と反射に使う
    Lighting,
    /// 背景に見えるだけ。照明は空の計算のまま
    Backdrop,
}

/// 高さとともに薄くなる霞。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Haze {
    /// 見通せる距離 (コントラストが 2% に落ちる所)
    pub visibility_km: f32,
    /// 濃さが 1/e になる高さ
    #[serde(default = "haze_height")]
    pub height_m: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Light {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub kind: LightKind,
    pub location: [f32; 3],
    /// スポットの向き
    #[serde(default = "down")]
    pub direction: [f32; 3],
    #[serde(default = "white")]
    pub color: [f32; 3],
    /// 全方向へ出したと考えたときの放射束 (W)。スポットも同じ値なら同じ明るさ
    pub power_w: f32,
    /// スポットの外側の角度 (全角、度)
    #[serde(default = "cone")]
    pub cone_deg: f32,
    #[serde(default = "yes")]
    pub visible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightKind {
    Point,
    Spot,
}

/// 世界の中に置く撮影用カメラ。観察用の視点とは別に保存する。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShotCamera {
    pub id: String,
    pub name: String,
    /// -Z を向く。拡大率は使わない
    pub transform: Transform,
    pub focal_length_mm: f32,
    pub sensor_height_mm: f32,
    pub near_m: f32,
    /// None なら環境の露出
    #[serde(default)]
    pub exposure_ev: Option<f32>,
    #[serde(default)]
    pub keyframes: Vec<Keyframe>,
}

impl ShotCamera {
    pub fn yfov(&self) -> f32 {
        2.0 * (self.sensor_height_mm / (2.0 * self.focal_length_mm)).atan()
    }
    pub fn pose(&self, time: Option<f32>) -> Transform {
        time.and_then(|t| sample(&self.keyframes, t)).unwrap_or(self.transform)
    }
    pub fn view(&self, time: Option<f32>, exposure: f32) -> View {
        let t = Transform { scale: [1.0; 3], ..self.pose(time) };
        View { pose: t.matrix(), yfov: self.yfov(), near: self.near_m, exposure_ev: self.exposure_ev.unwrap_or(exposure) }
    }
}

/// `target` を見る向き。
pub fn look_at(from: Vec3, target: Vec3) -> Option<Quat> {
    let back = (from - target).try_normalize()?;
    let right = Vec3::Y.cross(back).try_normalize().unwrap_or(Vec3::X);
    Some(Quat::from_mat3(&glam::Mat3::from_cols(right, back.cross(right), back)).normalize())
}

fn one() -> f32 {
    1.0
}
fn haze_height() -> f32 {
    600.0
}
fn down() -> [f32; 3] {
    [0.0, -1.0, 0.0]
}
fn white() -> [f32; 3] {
    [1.0; 3]
}
fn cone() -> f32 {
    45.0
}
fn yes() -> bool {
    true
}
fn sensor() -> f32 {
    24.0
}
fn near() -> f32 {
    0.1
}
fn focal() -> f32 {
    35.0
}

// ---- 操作 ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Snap {
    /// 一番低い所を地面に合わせる。location の y は地面からの高さになる
    Ground,
    /// さらに地面の傾きに合わせて倒す
    Align,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorldOp {
    Rename {
        name: String,
    },
    Place {
        asset_id: String,
        /// 省くと、造形でいま使っている版を固定する
        revision_id: Option<String>,
        name: Option<String>,
        #[serde(default)]
        location: [f32; 3],
        #[serde(default)]
        rotation_deg: [f32; 3],
        scale: Option<[f32; 3]>,
        snap: Option<Snap>,
        parent: Option<String>,
    },
    Group {
        name: String,
        #[serde(default)]
        location: [f32; 3],
        #[serde(default)]
        children: Vec<String>,
    },
    Update {
        node_id: String,
        name: Option<String>,
        location: Option<[f32; 3]>,
        rotation_deg: Option<[f32; 3]>,
        scale: Option<[f32; 3]>,
        snap: Option<Snap>,
        visible: Option<bool>,
        parent: Option<String>,
        #[serde(default)]
        clear_parent: bool,
        /// 置いたモデルの版を替える
        revision_id: Option<String>,
        /// 名前の合う材質だけを差し替える。全体を置き換え、空なら元に戻す
        materials: Option<Vec<Material>>,
        keyframes: Option<Vec<KeyArg>>,
    },
    Duplicate {
        node_id: String,
        #[serde(default)]
        offset: [f32; 3],
    },
    /// ノード・道路・散布・ライト・カメラを外す。モデルと履歴は消えない
    Remove {
        id: String,
    },
    SetTerrain {
        terrain: Terrain,
    },
    ClearTerrain {},
    /// id があれば置き換え、無ければ足す
    SetRoad {
        id: Option<String>,
        name: String,
        road: Road,
    },
    SetScatter {
        id: Option<String>,
        name: String,
        asset_id: String,
        revision_id: Option<String>,
        #[serde(default = "yes")]
        visible: bool,
        rules: Rules,
    },
    /// 書いた項目だけが変わる。null で hdri・haze・time を外す
    SetEnvironment {
        environment: serde_json::Map<String, Value>,
    },
    SetLight {
        light: Light,
    },
    SetCamera {
        id: Option<String>,
        name: String,
        location: [f32; 3],
        rotation_deg: Option<[f32; 3]>,
        look_at: Option<[f32; 3]>,
        #[serde(default = "focal")]
        focal_length_mm: f32,
        #[serde(default = "sensor")]
        sensor_height_mm: f32,
        #[serde(default = "near")]
        near_m: f32,
        exposure_ev: Option<f32>,
        #[serde(default)]
        keyframes: Vec<CameraKey>,
    },
    UseCamera {
        camera_id: String,
    },
    /// カメラの動きのひな型を、直せるキーとして入れる (契約 §20)
    MoveCamera(crate::movie::Move),
    BakeContact(crate::motion::BakeContact),
    SimulateBody(crate::motion::Body),
    ClearImpacts {},
    SetWeather(Weather),
    SetUsage {
        node_id: String,
        role: Role,
        partial: bool,
        baked_light: bool,
    },
    ApplyMotion(crate::motion::Motion),
    ApplyClip(crate::motion::Transfer),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyArg {
    pub time: f32,
    pub location: [f32; 3],
    pub rotation_deg: Option<[f32; 3]>,
    pub scale: Option<[f32; 3]>,
    /// 次のキーまでの進み方
    #[serde(default, skip_serializing_if = "Ease::is_linear")]
    pub ease: Ease,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraKey {
    pub time: f32,
    pub location: [f32; 3],
    pub rotation_deg: Option<[f32; 3]>,
    pub look_at: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Ease::is_linear")]
    pub ease: Ease,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edited {
    pub world_id: String,
    pub generation: u64,
    /// 操作ごとの、できたか変わったものの ID
    pub ids: Vec<Option<String>>,
}

// ---- 描く ----

/// 同じモデルを同じ材質で置いたもの。形状は 1 つだけ持つ。
#[derive(Clone)]
pub struct Batch {
    pub key: String,
    pub name: String,
    pub model: Arc<Model>,
    pub worlds: Vec<Mat4>,
    /// `worlds` と同じ並びの、ノードか散布の ID。地形と道路は空、粒は @grain
    pub owners: Vec<String>,
    /// 名前の合う材質の差し替え
    pub materials: Vec<Material>,
    /// 遠くで代わりに描く、粗い形 (画面の表示だけに使う)
    pub far: Option<(String, Arc<Model>)>,
}

impl Batch {
    pub fn is_particle(&self) -> bool {
        self.key.starts_with("grain:")
    }
}

/// 世界の光。
pub struct Atmosphere {
    pub key: String,
    /// 背景 (露出前)
    pub background: Arc<EnvMap>,
    pub lighting: Lighting,
    pub sun: Sun,
    /// 照明に使った全周画像。Cycles にも渡す
    pub light_source: Arc<EnvMap>,
}

#[derive(Clone)]
pub struct Frame {
    /// 中身が変わるたびに変わる番号。描く側が、送り直すかどうかを決める
    pub id: u64,
    pub batches: Vec<Batch>,
    pub atmosphere: Arc<Atmosphere>,
    pub lights: Vec<Light>,
    pub haze: Option<Haze>,
    pub exposure_ev: f32,
    pub instances: usize,
    pub warnings: Vec<String>,
}

/// カメラの姿勢 (カメラ → 世界。-Z を向く)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub pose: Mat4,
    pub yfov: f32,
    pub near: f32,
    pub exposure_ev: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Draft,
    #[default]
    Standard,
    High,
}

pub struct WorldRequest<'a> {
    pub frame: &'a Frame,
    pub view: View,
    pub width: u32,
    pub height: u32,
    pub quality: Quality,
    /// 露出前の線形の値も返す
    pub linear: bool,
}

pub struct WorldImage {
    pub png: Vec<u8>,
    pub linear: Option<Vec<[f32; 3]>>,
    pub stats: Value,
    /// GPU に載らず、描けなかったもの
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureParams {
    /// 読んだ世界自体と照合する。前のクライアントは省略できる。
    #[serde(default)]
    pub base_generation: Option<u64>,
    pub world_id: String,
    /// 省くと、使用中のカメラ
    pub camera_id: Option<String>,
    /// カメラの代わりに、この位置から見る
    pub eye: Option<[f32; 3]>,
    pub look_at: Option<[f32; 3]>,
    #[serde(default = "w")]
    pub width: u32,
    #[serde(default = "h")]
    pub height: u32,
    #[serde(default)]
    pub quality: Quality,
    /// キーフレームの時刻 (秒)
    pub time: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldRenderParams {
    pub world_id: String,
    pub camera_id: Option<String>,
    #[serde(default = "w")]
    pub width: u32,
    #[serde(default = "h")]
    pub height: u32,
    #[serde(default = "samples")]
    pub samples: u32,
    pub time: Option<f32>,
    /// 指定時は、界との比較を省いて被写界深度を付けた完成画像を残す。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lens: Option<CineLens>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cpu: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_generation: Option<u64>,
    /// 頼んだときの世界の版。待っている間に編集されても、この版を描く
    #[serde(default)]
    pub head: Option<HeadRef>,
}
fn w() -> u32 {
    960
}
fn h() -> u32 {
    540
}
fn samples() -> u32 {
    128
}

/// 重い前計算の置き場。中身は入力のハッシュで引くので、古い値が使われることはない。
#[derive(Clone, Default)]
pub struct Derived(Arc<Mutex<Kept>>);

/// (入力のハッシュ, 結果)。使った順に並ぶ
type Kept = Vec<(String, Arc<dyn Any + Send + Sync>)>;

impl Derived {
    fn get<T: Any + Send + Sync>(&self, key: String, make: impl FnOnce() -> Result<T>) -> Result<Arc<T>> {
        let find = |c: &mut Kept| {
            let i = c.iter().position(|(k, _)| *k == key)?;
            // 使ったものを後ろへ回し、古いものから捨てる
            let e = c.remove(i);
            let v = e.1.clone().downcast::<T>().ok();
            c.push(e);
            v
        };
        if let Some(v) = find(&mut self.0.lock().unwrap()) {
            return Ok(v);
        }
        let v = Arc::new(make()?);
        let mut c = self.0.lock().unwrap();
        c.push((key, v.clone()));
        if c.len() > 64 {
            c.remove(0);
        }
        Ok(v)
    }
}

/// 地面と、その形。
pub struct Land {
    pub ground: Ground,
    pub model: Option<Arc<Model>>,
}

fn key(kind: &str, v: &impl Serialize) -> String {
    format!("{kind}:{}", sha256(json!(v).to_string().as_bytes()))
}

pub fn capabilities() -> Value {
    json!({"scenes": true, "instancing": true, "lod": "generated conifers only", "terrain": ["flat", "slope", "mountains", "height_map"], "roads": true, "scatter": true, "sky": "single + multiple scattering",
        "hdri": ["lighting", "backdrop"], "haze": true, "lights": ["sun", "point", "spot"], "shadows": ["sun", "point", "spot"], "local_shadow_limit": SHADOW_LIGHTS, "ambient_occlusion": true,
        "textures": ["base_color", "metallic_roughness", "normal", "occlusion", "emissive"], "clearcoat": true, "reflections": "sky + surroundings of up to 8 glossy objects", "alpha": ["mask", "blend"], "cameras": true, "cycles_comparison": true,
        "camera_moves": ["dolly", "orbit", "truck"], "movie": {"format": "mp4 (needs Blender) or png_sequence", "fps": crate::movie::FPS, "max_frames": crate::movie::MAX_FRAMES, "audio": false},
        "glb_transmission": {"constants": ["transmissionFactor", "ior"], "world_preview": "opaque via alpha blend, no refraction", "cycles": "forward GLB extensions", "transmission_texture": false},
        "contact":{"body":"fixed orientation, 240 Hz, single plane","plane":"slope","pin":"sampled","impacts":["snow","powder","sand","soil"],"weather":["local_snowfall","wind","gravity","foliage"]},
        "not_implemented": ["general_rigid_body","cloth","smoke","rain","snow_accumulation","refraction", "clouds", "water", "depth_of_field", "motion_blur", "movie_to_phone", "general_lod", "usd", "global_illumination"]})
}

impl Environment {
    pub fn sun(&self) -> [f32; 2] {
        self.time.map_or([self.sun_elevation_deg, self.sun_azimuth_deg], |t| sun_at(t.latitude_deg, t.day_of_year, t.hour))
    }

    fn sky(&self) -> Sky {
        let [e, a] = self.sun();
        Sky {
            // 地平線のはるか下は、どこまで沈んでも同じ夜として扱う
            sun_elevation_deg: e.max(-10.0),
            sun_azimuth_deg: a,
            aerosol: self.aerosol,
            ground_albedo: self.ground_albedo,
            altitude_m: self.altitude_m,
        }
    }

    pub fn check(&self) -> Result<()> {
        if self.time.is_none() && !(-10.0..=90.0).contains(&self.sun_elevation_deg) {
            return Err(KaiError::invalid("太陽の高度は -10〜90 度で指定してください"));
        }
        if let Some(t) = self.time
            && (!(-90.0..=90.0).contains(&t.latitude_deg) || !(1..=366).contains(&t.day_of_year) || !(0.0..=24.0).contains(&t.hour))
        {
            return Err(KaiError::invalid("緯度は ±90 度、日は 1〜366、時刻は 0〜24 で指定してください"));
        }
        self.sky().check()?;
        let gain = |v: f32| (0.0..=1000.0).contains(&v);
        if !gain(self.sun_intensity)
            || !gain(self.sky_intensity)
            || self.hdri.as_ref().is_some_and(|h| !gain(h.intensity) || h.rotation_deg.abs() > 3600.0)
        {
            return Err(KaiError::invalid("明るさの倍率は 0〜1000 で指定してください"));
        }
        if !(-16.0..=24.0).contains(&self.exposure_ev) {
            return Err(KaiError::invalid("露出は -16〜24 EV で指定してください"));
        }
        if self.haze.is_some_and(|h| !(0.05..=1000.0).contains(&h.visibility_km) || !(1.0..=20_000.0).contains(&h.height_m)) {
            return Err(KaiError::invalid("見通しは 0.05〜1000 km、霞の高さは 1〜20000 m で指定してください"));
        }
        Ok(())
    }
}

fn check_text(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.chars().count() > 80 {
        return Err(KaiError::invalid("名前は 1〜80 文字で指定してください"));
    }
    Ok(())
}

pub(crate) fn check_keys(k: &mut Vec<Keyframe>) -> Result<()> {
    if k.len() > 10_000 {
        return Err(KaiError::new("limit_exceeded", "キーフレームが多すぎます"));
    }
    for f in k.iter() {
        f.transform.check()?;
        if !(0.0..=86_400.0).contains(&f.time) {
            return Err(KaiError::invalid("キーフレームの時刻が不正です"));
        }
    }
    k.sort_by(|a, b| a.time.total_cmp(&b.time));
    k.dedup_by(|b, a| {
        let same = a.time == b.time;
        if same {
            *a = *b;
        }
        same
    });
    Ok(())
}

fn limit(n: usize, max: usize, what: &str) -> Result<()> {
    if n > max {
        return Err(KaiError::new("limit_exceeded", format!("{what}は {max} 個までです")));
    }
    Ok(())
}

impl WorldState {
    fn new(name: &str) -> Self {
        Self {
            seq: 0,
            parent: None,
            created_at: String::new(),
            origin: String::new(),
            label: String::new(),
            name: name.into(),
            environment: Environment::default(),
            terrain: None,
            roads: vec![],
            scatters: vec![],
            nodes: vec![],
            lights: vec![],
            cameras: vec![],
            active_camera: None,
            weather: Weather::default(),
            usage: Default::default(),
            impacts: vec![],
            bodies: Default::default(),
        }
    }

    pub(crate) fn node(&mut self, id: &str) -> Result<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id).ok_or_else(|| KaiError::not_found(format!("配置 {id} がありません")))
    }

    pub fn camera(&self, id: Option<&str>) -> Result<&ShotCamera> {
        let id =
            id.or(self.active_camera.as_deref()).ok_or_else(|| KaiError::invalid("カメラがありません。set_camera で置いてください"))?;
        self.cameras.iter().find(|c| c.id == id).ok_or_else(|| KaiError::not_found(format!("カメラ {id} がありません")))
    }

    /// 使っているモデルの版 (asset, revision)。
    pub fn revisions(&self) -> Vec<(&str, &str)> {
        let nodes = self.nodes.iter().filter_map(|n| Some((n.asset.as_deref()?, n.revision.as_deref()?)));
        let mut v: Vec<_> = nodes.chain(self.scatters.iter().map(|s| (s.asset_id.as_str(), s.revision_id.as_str()))).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// ID ごとの動きのキー。`world_inspect` で頼まれたときに返す。
    pub fn motions(&self) -> Value {
        let view = |keys: &[Keyframe]| -> Value {
            let of = |k: &Keyframe| json!({"time": k.time, "location": k.transform.translation, "rotation_deg": k.transform.euler_deg(), "scale": k.transform.scale, "ease": k.ease});
            keys.iter().map(of).collect()
        };
        let all = self.nodes.iter().map(|n| (&n.id, &n.keyframes)).chain(self.cameras.iter().map(|c| (&c.id, &c.keyframes)));
        all.filter(|(_, k)| !k.is_empty()).map(|(id, k)| (id.clone(), view(k))).collect::<serde_json::Map<_, _>>().into()
    }

    pub fn duration(&self) -> f32 {
        let keys = self.nodes.iter().map(|n| &n.keyframes).chain(self.cameras.iter().map(|c| &c.keyframes));
        let end = self
            .impacts
            .iter()
            .map(|b| b.event.time_s + if b.event.particles > 0 { 2. } else { 0. })
            .fold(if self.has_weather_motion() { 2. } else { 0. }, f32::max);
        keys.filter_map(|k| k.last()).fold(end.min(86400.), |a, k| a.max(k.time))
    }

    /// 全部の操作を終えた後の整合。
    fn check(&self) -> Result<()> {
        limit(self.nodes.len(), MAX_NODES, "配置")?;
        limit(self.roads.len(), MAX_ROADS, "道路")?;
        limit(self.scatters.len(), 64, "散布")?;
        limit(self.scatters.iter().map(|s| s.rules.max_count).sum(), MAX_INSTANCES, "散布の max_count の合計")?;
        limit(self.lights.len(), MAX_LIGHTS, "ライト")?;
        limit(self.cameras.len(), MAX_CAMERAS, "カメラ")?;
        let parent: std::collections::HashMap<&str, Option<&str>> =
            self.nodes.iter().map(|n| (n.id.as_str(), n.parent.as_deref())).collect();
        for n in &self.nodes {
            n.transform.check()?;
            let (mut cur, mut left) = (n.parent.as_deref(), self.nodes.len());
            while let Some(p) = cur {
                if left == 0 || p == n.id {
                    return Err(KaiError::invalid("自分の子孫を親にはできません"));
                }
                left -= 1;
                cur = *parent.get(p).ok_or_else(|| KaiError::not_found(format!("親の配置 {p} がありません")))?;
            }
        }
        self.check_conditions()?;
        self.environment.check()
    }
}

impl Kai {
    // ---- 世界の一覧と編集 ----

    pub fn create_world(&self, store: &Store, edit: &Edit, name: &str) -> Result<Edited> {
        check_text(name)?;
        let tx = store.begin()?;
        if let Some(done) = tx.replay::<Edited>(edit)? {
            return Ok(done);
        }
        limit(tx.snap.project.worlds.len() + 1, MAX_WORLDS, "世界")?;
        let done = Edited { world_id: new_id("wld"), generation: 1, ids: vec![] };
        tx.commit_world(edit, &done.world_id, WorldState::new(name), &done)?;
        Ok(done)
    }

    pub fn list_worlds(&self, store: &Store) -> Result<Vec<Value>> {
        let project = store.load()?.project;
        Ok(project
            .worlds
            .iter()
            .map(|w| match store.load_world(&project, &w.id) {
                Ok((r, s, _)) => {
                    json!({"world_id": w.id, "name": s.name, "generation": r.generation, "nodes": s.nodes.len(), "scatters": s.scatters.len(), "cameras": s.cameras.len(), "updated_at": s.created_at})
                }
                Err(e) => json!({"world_id": w.id, "error": e}),
            })
            .collect())
    }

    pub fn world(&self, store: &Store, id: &str) -> Result<(WorldRef, WorldState, Vec<String>)> {
        let snap = store.load()?;
        Self::world_from_snapshot(store, &snap, id)
    }

    fn world_from_snapshot(store: &Store, snap: &crate::store::Snapshot, id: &str) -> Result<(WorldRef, WorldState, Vec<String>)> {
        let (at, state, mut warnings) = store.load_world(&snap.project, id)?;
        warnings.extend(snap.warnings.iter().cloned());
        Ok((at, state, warnings))
    }

    // 復旧時の generation は編集の競合を避けるための値。撮影する内容の世代としては使えない。
    pub(crate) fn shot_world(store: &Store, id: &str) -> Result<(WorldRef, WorldState)> {
        let snap = store.load()?;
        let (at, state, warnings) = store.load_world(&snap.project, id)?;
        if !snap.warnings.is_empty() || !warnings.is_empty() {
            return Err(KaiError::corrupt("復旧した版です。作品と世界の内容を確認し、保存し直してからやり直してください"));
        }
        Ok((at, state))
    }

    /// 操作の列をまとめて適用する。1 つでも失敗すれば、何も変わらない。
    pub fn edit_world(&self, store: &Store, edit: &Edit, id: &str, ops: &[WorldOp]) -> Result<Edited> {
        if ops.is_empty() || ops.len() > MAX_OPS {
            return Err(KaiError::invalid(format!("操作は 1〜{MAX_OPS} 個で渡してください")));
        }
        let tx = store.begin()?;
        if let Some(done) = tx.replay::<Edited>(edit)? {
            return Ok(done);
        }
        let (r, mut state, warnings) = store.load_world(&tx.snap.project, id)?;
        check_world_base(edit.base_generation, r.generation)?;
        if ops.iter().any(|o| matches!(o, WorldOp::BakeContact(_) | WorldOp::SimulateBody(_)))
            && (ops.len() != 1 || edit.base_generation.is_none())
        {
            return Err(KaiError::invalid("ベイクには世界の世代を指定し、単独で実行してください"));
        }
        if ops.iter().any(|op| {
            matches!(
                op,
                WorldOp::ApplyMotion(_)
                    | WorldOp::ApplyClip(_)
                    | WorldOp::BakeContact(_)
                    | WorldOp::SimulateBody(_)
                    | WorldOp::SetWeather(_)
                    | WorldOp::SetUsage { .. }
                    | WorldOp::ClearImpacts {}
            )
        }) && (!tx.snap.warnings.is_empty() || !warnings.is_empty())
        {
            return Err(KaiError::corrupt("復旧した版です。内容を確認して保存し直してから動きを付けてください"));
        }
        let mut library: Option<crate::motion::Library> = None;
        for op in ops {
            if let WorldOp::ApplyClip(t) = op {
                if let Some(source) = &library {
                    if source.revision_id != t.revision_id {
                        return Err(KaiError::invalid("一度の編集では同じ版のクリップを使ってください"));
                    }
                } else {
                    library = Some(self.clip_source(store, &tx.snap.state, &t.revision_id)?);
                }
            }
        }
        let mut expanded = 0;
        let mut ids = Vec::with_capacity(ops.len());
        for (i, op) in ops.iter().enumerate() {
            ids.push(
                self.apply(store, &tx.snap.state, &mut state, op, library.as_ref())
                    .map_err(|e| KaiError::new(&e.code, format!("{} 番目の操作: {} (何も変えていません)", i + 1, e.message)))?,
            );
            let changed = match op {
                WorldOp::ApplyMotion(m) => Some(&m.node_id),
                WorldOp::ApplyClip(t) => Some(&t.node_id),
                _ => None,
            };
            if let Some(node) = changed {
                expanded += state.node(node)?.keyframes.len();
                limit(expanded, 20_000, "動きの展開結果のキー")?;
            }
        }
        state.check()?;
        // 保存した後で「作れない」と分かることがないよう、地形と散布はここで作ってみる
        if ops.iter().any(|o| {
            matches!(
                o,
                WorldOp::SetTerrain { .. }
                    | WorldOp::ClearTerrain {}
                    | WorldOp::SetRoad { .. }
                    | WorldOp::SetScatter { .. }
                    | WorldOp::Remove { .. }
            )
        }) {
            let land = self.land(store, &state)?;
            for s in &state.scatters {
                self.placements(&state, &land, s)?;
            }
        }
        let done = Edited { world_id: id.into(), generation: r.generation + 1, ids };
        tx.commit_world(edit, id, state, &done)?;
        Ok(done)
    }

    pub fn step_world(&self, store: &Store, id: &str, base: Option<u64>, forward: bool) -> Result<u64> {
        let tx = store.begin()?;
        let (r, _, _) = store.load_world(&tx.snap.project, id)?;
        check_world_base(base, r.generation)?;
        Ok(tx.step_world(id, forward)?.generation)
    }

    /// 固定する版を決める。別のモデルの版は受け付けない。
    fn pin(&self, store: &Store, scene: &SceneState, asset_id: &str, revision: Option<&str>) -> Result<(String, String)> {
        let asset = crate::service::find_asset(scene, asset_id)?;
        let id = revision.unwrap_or(&asset.current);
        if store.revision(id)?.asset_id != asset_id {
            return Err(KaiError::invalid("このモデルの版ではありません"));
        }
        Ok((asset.name.clone(), id.into()))
    }

    fn apply(
        &self,
        store: &Store,
        scene: &SceneState,
        s: &mut WorldState,
        op: &WorldOp,
        library: Option<&crate::motion::Library>,
    ) -> Result<Option<String>> {
        if !s.impacts.is_empty() && matches!(op, WorldOp::SetTerrain { .. } | WorldOp::SetRoad { .. } | WorldOp::ClearTerrain {}) {
            return Err(KaiError::invalid("地形の変更前に跡と飛散を外してください"));
        }
        Ok(match op.clone() {
            WorldOp::SimulateBody(b) => {
                b.apply(self, store, s)?;
                Some(b.node_id)
            }
            WorldOp::BakeContact(b) => {
                b.apply(self, store, s)?;
                Some(b.node_id)
            }
            WorldOp::ClearImpacts {} => {
                s.impacts.clear();
                None
            }
            WorldOp::SetWeather(w) => {
                w.check()?;
                s.weather = w;
                None
            }
            WorldOp::SetUsage { node_id, role, partial, baked_light } => {
                if s.node(&node_id)?.revision.is_none() {
                    return Err(KaiError::invalid("モデルのある配置を選んでください"));
                }
                let u = Usage { role, partial, baked_light };
                if u == Usage::default() {
                    s.usage.remove(&node_id);
                } else {
                    s.usage.insert(node_id.clone(), u);
                }
                Some(node_id)
            }
            WorldOp::Rename { name } => {
                check_text(&name)?;
                s.name = name;
                None
            }
            WorldOp::Place { asset_id, revision_id, name, location, rotation_deg, scale, snap, parent } => {
                let (title, revision) = self.pin(store, scene, &asset_id, revision_id.as_deref())?;
                let name = name.unwrap_or(title);
                check_text(&name)?;
                let mut t = Transform { translation: location, scale: scale.unwrap_or([1.0; 3]), ..Default::default() };
                t.set_euler_deg(rotation_deg);
                let id = new_id("nod");
                s.nodes.push(Node {
                    id: id.clone(),
                    name,
                    parent,
                    asset: Some(asset_id),
                    revision: Some(revision),
                    transform: t,
                    material: None,
                    materials: vec![],
                    visible: true,
                    keyframes: vec![],
                });
                if let Some(how) = snap {
                    self.snap(store, s, &id, how)?;
                }
                Some(id)
            }
            WorldOp::Group { name, location, children } => {
                check_text(&name)?;
                let id = new_id("nod");
                s.nodes.push(Node {
                    id: id.clone(),
                    name,
                    parent: None,
                    asset: None,
                    revision: None,
                    transform: Transform { translation: location, ..Default::default() },
                    material: None,
                    materials: vec![],
                    visible: true,
                    keyframes: vec![],
                });
                // 先に全部の動かし方を決める。まとめる物どうしが親子でも、互いの付け替えに左右されない
                let moves = children
                    .iter()
                    .map(|c| {
                        Ok((
                            c,
                            Mat4::from_translation(-Vec3::from(location)) * still_parent(&s.nodes, s.nodes.iter().find(|n| n.id == *c))?,
                        ))
                    })
                    .collect::<Result<Vec<_>>>()?;
                for (c, m) in moves {
                    let n = s.node(c)?;
                    if n.parent.as_ref() != Some(&id) {
                        reframe(n, m)?;
                        n.parent = Some(id.clone());
                    }
                }
                Some(id)
            }
            WorldOp::Update {
                node_id,
                name,
                location,
                rotation_deg,
                scale,
                snap,
                visible,
                parent,
                clear_parent,
                revision_id,
                materials,
                keyframes,
            } => {
                if let Some(r) = &revision_id {
                    let asset = s.node(&node_id)?.asset.clone().ok_or_else(|| KaiError::invalid("まとまりには版がありません"))?;
                    self.pin(store, scene, &asset, Some(r))?;
                }
                let n = s.node(&node_id)?;
                if let Some(v) = name {
                    check_text(&v)?;
                    n.name = v;
                }
                if let Some(v) = location {
                    n.transform.translation = v;
                }
                if let Some(v) = rotation_deg {
                    n.transform.set_euler_deg(v);
                }
                if let Some(v) = scale {
                    n.transform.scale = v;
                }
                if let Some(v) = visible {
                    n.visible = v;
                }
                if clear_parent {
                    n.parent = None;
                }
                if parent.is_some() {
                    n.parent = parent;
                }
                if revision_id.is_some() {
                    n.revision = revision_id;
                }
                if let Some(m) = materials {
                    limit(m.len(), 256, "材質の差し替え")?;
                    for m in &m {
                        m.check()?;
                    }
                    n.materials = m;
                }
                if let Some(k) = keyframes {
                    let at = n.transform;
                    n.keyframes = k.into_iter().map(|k| Keyframe { time: k.time, transform: key_pose(at, &k), ease: k.ease }).collect();
                    check_keys(&mut n.keyframes)?;
                }
                if let Some(how) = snap {
                    self.snap(store, s, &node_id, how)?;
                }
                Some(node_id)
            }
            WorldOp::Duplicate { node_id, offset } => {
                // まとまりなら、中身ごと複製する
                let mut from = vec![node_id.clone()];
                let mut i = 0;
                while i < from.len() {
                    from.extend(s.nodes.iter().filter(|n| n.parent.as_ref() == Some(&from[i])).map(|n| n.id.clone()).collect::<Vec<_>>());
                    i += 1;
                    limit(from.len(), MAX_NODES, "配置")?;
                }
                let ids: Vec<String> = from.iter().map(|_| new_id("nod")).collect();
                for (k, id) in from.iter().enumerate() {
                    let mut n = s.node(id)?.clone();
                    n.id = ids[k].clone();
                    if let Some(u) = s.usage.get(id).copied() {
                        s.usage.insert(n.id.clone(), u);
                    }
                    if k == 0 {
                        reframe(&mut n, Mat4::from_translation(offset.into()))?;
                    } else {
                        n.parent = n.parent.and_then(|p| from.iter().position(|f| *f == p)).map(|i| ids[i].clone());
                    }
                    s.nodes.push(n);
                }
                Some(ids[0].clone())
            }
            WorldOp::Remove { id } => {
                let count = |s: &WorldState| s.nodes.len() + s.roads.len() + s.scatters.len() + s.lights.len() + s.cameras.len();
                let before = count(s);
                let parent = s.nodes.iter().find(|n| n.id == id).map(|n| (n.parent.clone(), n.transform));
                if let Some(n) = s.nodes.iter().find(|n| n.id == id && !n.keyframes.is_empty())
                    && s.nodes.iter().any(|c| c.parent.as_deref() == Some(&id))
                {
                    return Err(KaiError::new(
                        "unsupported",
                        format!(
                            "動いている「{}」を外すと、中の物の動きを保てません。先に動きを消すか、中の物も一緒に外してください",
                            n.name
                        ),
                    ));
                }
                s.bodies.remove(&id);
                s.usage.remove(&id);
                s.nodes.retain(|n| n.id != id);
                if let Some((parent, at)) = parent {
                    for n in s.nodes.iter_mut().filter(|n| n.parent.as_deref() == Some(&id)) {
                        n.parent = parent.clone();
                        // まとまりを外しても、中身の見えている位置を変えない
                        reframe(n, at.matrix())?;
                    }
                }
                if let Some(i) = s.roads.iter().position(|r| r.id == id) {
                    // 散布は道路を番号で指すので、消した分だけ詰める
                    for x in &mut s.scatters {
                        match &mut x.rules.along_road {
                            Some(a) if a.road == i => {
                                return Err(KaiError::new(
                                    "unsupported",
                                    format!("散布「{}」がこの道路に沿っています。先に散布を外すか、別の道路に替えてください", x.name),
                                ));
                            }
                            Some(a) if a.road > i => a.road -= 1,
                            _ => {}
                        }
                    }
                    s.roads.remove(i);
                }
                s.scatters.retain(|n| n.id != id);
                s.lights.retain(|n| n.id != id);
                s.cameras.retain(|n| n.id != id);
                if count(s) == before {
                    return Err(KaiError::not_found(format!("{id} がありません")));
                }
                if s.active_camera.as_deref() == Some(&id) {
                    s.active_camera = s.cameras.first().map(|c| c.id.clone());
                }
                Some(id)
            }
            WorldOp::SetTerrain { terrain } => {
                terrain.check()?;
                s.terrain = Some(terrain);
                None
            }
            WorldOp::ClearTerrain {} => {
                s.terrain = None;
                None
            }
            WorldOp::SetRoad { id, name, road } => {
                check_text(&name)?;
                road.check()?;
                Some(upsert(&mut s.roads, id, "road", |id| RoadItem { id, name, road }, |r| &r.id)?)
            }
            WorldOp::SetScatter { id, name, asset_id, revision_id, visible, rules } => {
                check_text(&name)?;
                rules.check()?;
                // 直すときに版を省いたら、固定してある版を保つ (INV-013)
                let kept = s.scatters.iter().find(|x| Some(&x.id) == id.as_ref() && x.asset_id == asset_id).map(|x| x.revision_id.clone());
                let (_, revision_id) = self.pin(store, scene, &asset_id, revision_id.or(kept).as_deref())?;
                Some(upsert(&mut s.scatters, id, "sct", |id| ScatterItem { id, name, asset_id, revision_id, visible, rules }, |r| &r.id)?)
            }
            WorldOp::SetEnvironment { environment } => {
                let mut v = json!(s.environment);
                for (k, x) in environment {
                    v[k] = x;
                }
                let e: Environment =
                    serde_json::from_value(v).map_err(|e| KaiError::invalid(format!("環境の値が正しくありません: {e}")))?;
                e.check()?;
                if let Some(h) = &e.hdri {
                    self.hdri(store, &h.resource)?;
                }
                s.environment = e;
                None
            }
            WorldOp::SetLight { light } => {
                check_text(&light.name)?;
                let finite = light.location.iter().chain(&light.direction).all(|v| v.is_finite() && v.abs() <= 1.0e6);
                if !finite
                    || Vec3::from(light.direction).length() < 1.0e-6
                    || !light.color.iter().all(|v| (0.0..=1.0).contains(v))
                    || !(0.0..=1.0e9).contains(&light.power_w)
                    || !(1.0..=179.0).contains(&light.cone_deg)
                {
                    return Err(KaiError::invalid("ライトの値が範囲外です"));
                }
                let id = (!light.id.is_empty()).then(|| light.id.clone());
                Some(upsert(&mut s.lights, id, "lgt", |id| Light { id, ..light }, |r| &r.id)?)
            }
            WorldOp::SetCamera {
                id,
                name,
                location,
                rotation_deg,
                look_at,
                focal_length_mm,
                sensor_height_mm,
                near_m,
                exposure_ev,
                keyframes,
            } => {
                check_text(&name)?;
                if !(1.0..=2000.0).contains(&focal_length_mm)
                    || !(1.0..=200.0).contains(&sensor_height_mm)
                    || !(0.001..=100.0).contains(&near_m)
                {
                    return Err(KaiError::invalid(
                        "焦点距離は 1〜2000 mm、センサーの高さは 1〜200 mm、手前の限界は 0.001〜100 m で指定してください",
                    ));
                }
                if exposure_ev.is_some_and(|e| !(-16.0..=24.0).contains(&e)) {
                    return Err(KaiError::invalid("露出は -16〜24 EV で指定してください"));
                }
                let transform = aim(location, rotation_deg, look_at)?;
                let mut keyframes = keyframes
                    .iter()
                    .map(|k| Ok(Keyframe { time: k.time, transform: aim(k.location, k.rotation_deg, k.look_at)?, ease: k.ease }))
                    .collect::<Result<Vec<_>>>()?;
                check_keys(&mut keyframes)?;
                let id = upsert(
                    &mut s.cameras,
                    id,
                    "cam",
                    |id| ShotCamera { id, name, transform, focal_length_mm, sensor_height_mm, near_m, exposure_ev, keyframes },
                    |r| &r.id,
                )?;
                s.active_camera.get_or_insert(id.clone());
                Some(id)
            }
            WorldOp::UseCamera { camera_id } => {
                s.camera(Some(&camera_id))?;
                s.active_camera = Some(camera_id.clone());
                Some(camera_id)
            }
            WorldOp::ApplyClip(t) => {
                let mut keys = library.ok_or_else(|| KaiError::invalid("参照元のクリップがありません"))?.keys(s, &t)?;
                check_keys(&mut keys)?;
                s.node(&t.node_id)?.keyframes = keys;
                Some(t.node_id)
            }
            WorldOp::ApplyMotion(m) => {
                let mut keys = m.keys(s)?;
                check_keys(&mut keys)?;
                s.node(&m.node_id)?.keyframes = keys;
                Some(m.node_id)
            }
            WorldOp::MoveCamera(m) => {
                let i = s.cameras.iter().position(|c| c.id == m.camera_id);
                let i = i.ok_or_else(|| KaiError::not_found(format!("カメラ {} がありません", m.camera_id)))?;
                let land = self.land(store, s)?;
                let (places, shown) = (world_matrices(&s.nodes, Some(m.start)), visible_nodes(&s.nodes));
                let placed = s.nodes.iter().filter(|n| shown.contains(n.id.as_str())).filter_map(|n| {
                    let model = store.revision(n.revision.as_ref()?).and_then(|r| self.model(store, &r)).ok()?;
                    kai_geom::measure::model_bounds(&model, places[n.id.as_str()])
                });
                let things: Vec<Bounds> = placed.collect();
                let mut keys = m.keys(&s.cameras[i], &land.ground, &things)?;
                check_keys(&mut keys)?;
                s.cameras[i].keyframes = keys;
                Some(m.camera_id)
            }
        })
    }

    /// ノードを地面に載せる。いまの y は、地面からの高さとして使う。
    fn snap(&self, store: &Store, s: &mut WorldState, id: &str, how: Snap) -> Result<()> {
        let n = s.node(id)?.clone();
        if n.parent.is_some() {
            return Err(KaiError::invalid("まとまりの中の配置は、直接は接地できません。まとまりごと動かしてください"));
        }
        let land = self.land(store, s)?;
        let [x, lift, z] = n.transform.translation;
        let probe = land.ground.probe(x, z);
        let mut t = n.transform;
        t.translation = [x, 0.0, z];
        if how == Snap::Align {
            t.rotation = (Quat::from_rotation_arc(Vec3::Y, probe.normal.into()) * t.quat()).normalize().to_array();
        }
        let low = match (&n.asset, &n.revision) {
            (Some(_), Some(r)) => {
                let m = self.model(store, &store.revision(r)?)?;
                // 自然物は埋まる部分を持つので、原点を地面に合わせる
                let natural = store.revision(r)?.recipe.is_some_and(|r| matches!(r.primitive, kai_geom::Primitive::Conifer { .. }));
                if natural {
                    0.0
                } else if how == Snap::Align {
                    // 倒す前の一番低い所。傾けた後の角ではなく、車輪などの接地面を合わせる
                    kai_geom::measure::model_bounds(&m, n.transform.matrix()).map_or(0.0, |b| b.min[1] - n.transform.translation[1])
                } else {
                    kai_geom::measure::model_bounds(&m, t.matrix()).map_or(0.0, |b| b.min[1])
                }
            }
            _ => 0.0,
        };
        let up = if how == Snap::Align { Vec3::from(probe.normal) } else { Vec3::Y };
        t.translation = (Vec3::new(x, probe.height_m + lift, z) - up * low).to_array();
        s.node(id)?.transform = t;
        Ok(())
    }

    // ---- 前計算 ----

    pub fn land(&self, store: &Store, s: &WorldState) -> Result<Arc<Land>> {
        let roads: Vec<&Road> = s.roads.iter().map(|r| &r.road).collect();
        self.derived.get(key("land", &(&s.terrain, &roads)), || {
            let map = match &s.terrain {
                Some(Terrain { relief: Relief::HeightMap { resource, .. }, .. }) => Some(HeightMap::read(&store.resource(resource)?)?),
                _ => None,
            };
            let roads: Vec<Road> = roads.iter().map(|r| (*r).clone()).collect();
            let ground = Ground::new(s.terrain.as_ref(), &roads, map)?;
            let model = ground.build().map(Arc::new);
            Ok(Land { ground, model })
        })
    }

    fn placements(&self, s: &WorldState, land: &Land, item: &ScatterItem) -> Result<Arc<Vec<Transform>>> {
        let roads: Vec<&Road> = s.roads.iter().map(|r| &r.road).collect();
        self.derived.get(key("scatter", &(&s.terrain, &roads, &item.rules)), || Ok(item.rules.place(&land.ground)?))
    }

    /// 界の生成器で作った木は、同じ seed から粗い形も作れる。
    fn far(&self, r: &Revision) -> Result<Option<(String, Arc<Model>)>> {
        let Some(kai_geom::Primitive::Conifer { height, seed, snow }) = r.recipe.as_ref().map(|r| r.primitive) else { return Ok(None) };
        let key = format!("far:{}", r.id);
        let m =
            self.derived.get(key.clone(), || Ok(Model { parts: kai_geom::nature::conifer_far(height, seed, snow), warnings: vec![] }))?;
        Ok(Some((key, m)))
    }

    fn hdri(&self, store: &Store, resource: &str) -> Result<Arc<EnvMap>> {
        if !resource.ends_with(".hdr") {
            return Err(KaiError::invalid("HDRI には、取り込んだ .hdr を指定してください"));
        }
        self.derived.get(format!("hdri:{resource}"), || Ok(EnvMap::read_hdr(&store.resource(resource)?, MAX_HDRI)?))
    }

    pub fn atmosphere(&self, store: &Store, e: &Environment) -> Result<Arc<Atmosphere>> {
        // 露出と霞は、この計算に入らない。素材を含まない既定の空だけを共有する (ADR 0043)。
        fn sky_key(e: &Environment) -> String {
            key("sky", &Environment { exposure_ev: 0.0, haze: None, ..e.clone() })
        }
        static DEFAULT_KEY: LazyLock<String> = LazyLock::new(|| sky_key(&Environment::default()));
        static DEFAULT_SKY: OnceLock<Arc<Atmosphere>> = OnceLock::new();
        let id = sky_key(e);
        let hdri = e.hdri.as_ref().map(|h| Ok::<_, KaiError>((h, self.hdri(store, &h.resource)?))).transpose()?;
        let make = || {
            let (sky, sun) = e.sky().compute(512);
            let sun = Sun { irradiance: sun.irradiance.map(|v| v * e.sun_intensity), ..sun };
            let sky = Arc::new(if e.sky_intensity == 1.0 { sky } else { sky.scaled(e.sky_intensity) });
            let image = hdri.map(|(h, m)| (h.mode, Arc::new(m.rotated(h.rotation_deg).scaled(h.intensity))));
            let source = match &image {
                Some((HdriMode::Lighting, m)) => m.clone(),
                _ => sky.clone(),
            };
            let background = image.map_or(sky, |(_, m)| m);
            Atmosphere { key: id.clone(), lighting: source.lighting(6), background, sun, light_source: source }
        };
        if e.hdri.is_none() && id == *DEFAULT_KEY {
            return Ok(DEFAULT_SKY.get_or_init(|| Arc::new(make())).clone());
        }
        self.derived.get(id.clone(), || Ok(make()))
    }

    /// 描くものを集める。画面・静止画・Cycles のすべてが、ここから始まる (INV-009)。
    pub fn frame(&self, store: &Store, s: &WorldState, time: Option<f32>) -> Result<Frame> {
        self.collect_frame(store, s, time, false)
    }

    pub(crate) fn collect_frame(&self, store: &Store, s: &WorldState, time: Option<f32>, strict: bool) -> Result<Frame> {
        let load = |rev: &str, asset: Option<&str>| {
            let r = store.revision(rev)?;
            if strict && (r.id != rev || Some(r.asset_id.as_str()) != asset) {
                return Err(KaiError::corrupt("撮影する配置のモデルと版が一致しません"));
            }
            Ok((self.model(store, &r)?, self.far(&r)?))
        };
        let land = self.land(store, s)?;
        let mut batches: Vec<Batch> = Vec::new();
        let mut warnings = Vec::new();
        if let Some(m) = &land.model {
            batches.push(Batch {
                key: key("land", &(&s.terrain, s.roads.iter().map(|r| &r.road).collect::<Vec<_>>())),
                name: "地形と道路".into(),
                model: m.clone(),
                worlds: vec![Mat4::IDENTITY],
                owners: vec![String::new()],
                materials: vec![],
                far: None,
            });
        }
        let (places, shown) = (world_matrices(&s.nodes, time), visible_nodes(&s.nodes));
        for n in s.nodes.iter().filter(|n| shown.contains(n.id.as_str())) {
            if strict && n.asset.is_some() != n.revision.is_some() {
                return Err(KaiError::corrupt("撮影する配置のモデルまたは版がありません"));
            }
            let Some(rev) = &n.revision else { continue };
            let world = places[n.id.as_str()];
            if let Some(b) = batches.iter_mut().find(|b| b.key == *rev && b.materials == n.materials) {
                b.worlds.push(world);
                b.owners.push(n.id.clone());
                continue;
            }
            match load(rev, n.asset.as_deref()) {
                Ok((model, far)) => batches.push(Batch {
                    key: rev.clone(),
                    name: n.name.clone(),
                    model,
                    worlds: vec![world],
                    owners: vec![n.id.clone()],
                    materials: n.materials.clone(),
                    far,
                }),
                Err(e) if strict => return Err(e),
                Err(e) => warnings.push(format!("「{}」を表示できません: {}", n.name, e.message)),
            }
        }
        for i in s.scatters.iter().filter(|i| i.visible) {
            let at = self.placements(s, &land, i)?;
            if at.is_empty() {
                warnings.push(format!("散布「{}」: 条件に合う場所がありません", i.name));
                continue;
            }
            match load(&i.revision_id, Some(&i.asset_id)) {
                Ok((model, far)) => batches.push(Batch {
                    key: i.revision_id.clone(),
                    name: i.name.clone(),
                    model,
                    worlds: at.iter().map(Transform::matrix).collect(),
                    owners: vec![i.id.clone(); at.len()],
                    materials: vec![],
                    far,
                }),
                Err(e) if strict => return Err(e),
                Err(e) => warnings.push(format!("散布「{}」を表示できません: {}", i.name, e.message)),
            }
        }
        let mut frame = Frame {
            id: Frame::next_id(),
            instances: batches.iter().map(|b| b.worlds.len()).sum(),
            batches,
            atmosphere: self.atmosphere(store, &s.environment)?,
            lights: s.lights.iter().filter(|l| l.visible).cloned().collect(),
            haze: s.environment.haze,
            exposure_ev: s.environment.exposure_ev,
            warnings,
        };
        s.check_conditions()?;
        if let Some(t) = time {
            frame.apply_conditions(s, t);
        }
        Ok(frame)
    }

    // ---- 見る ----

    pub fn inspect_world(&self, store: &Store, id: &str) -> Result<Value> {
        self.inspect_world_with_keys(store, id, false)
    }

    pub(crate) fn inspect_world_with_keys(&self, store: &Store, id: &str, keys: bool) -> Result<Value> {
        let snap = store.load()?;
        let (r, s, mut warnings) = Self::world_from_snapshot(store, &snap, id)?;
        let scene = snap.state;
        let land = self.land(store, &s)?;
        let current = |asset: &str| scene.assets.iter().find(|a| a.id == asset).map(|a| a.current.as_str());
        let mut nodes = Vec::new();
        let places = world_matrices(&s.nodes, None);
        for n in &s.nodes {
            let world = places[n.id.as_str()];
            let mut v = json!({"node_id": n.id, "name": n.name, "parent": n.parent, "asset_id": n.asset, "revision_id": n.revision, "visible": n.visible,
                "location": n.transform.translation, "rotation_deg": n.transform.euler_deg(), "scale": n.transform.scale, "materials": n.materials, "keyframes": n.keyframes.len()});
            if let (Some(a), Some(rev)) = (&n.asset, &n.revision) {
                // 新しい版があっても自動では替えず、あることだけを伝える
                v["newer_revision_id"] = json!(current(a).filter(|c| c != rev));
                match store.revision(rev).and_then(|r| Ok((self.model(store, &r)?, r))) {
                    Ok((m, rev)) => {
                        v["revision_number"] = json!(rev.number);
                        if let Some(b) = kai_geom::measure::model_bounds(&m, world) {
                            let c = b.center();
                            v["world_size"] = json!(b.size());
                            v["ground_gap_m"] = json!(b.min[1] - land.ground.height(c.x, c.z));
                        }
                    }
                    Err(e) => v["error"] = json!(e),
                }
            }
            nodes.push(v);
        }
        let mut scatters = Vec::new();
        for i in &s.scatters {
            let mut v = json!(i);
            v["placed"] = json!(self.placements(&s, &land, i)?.len());
            v["newer_revision_id"] = json!(current(&i.asset_id).filter(|c| *c != i.revision_id));
            scatters.push(v);
        }
        let roads: Vec<Value> = s
            .roads
            .iter()
            .zip(&land.ground.paths)
            .map(|(r, p)| json!({"id": r.id, "name": r.name, "road": r.road, "length_m": p.length(), "max_grade_percent": p.max_grade_percent()}))
            .collect();
        let [elevation, azimuth] = s.environment.sun();
        let air = self.atmosphere(store, &s.environment)?;
        if s.environment.hdri.as_ref().is_some_and(|h| h.mode == HdriMode::Backdrop) {
            warnings.push("HDRI は背景に見えるだけで、照明には使っていません".into());
        }
        let cameras: Vec<Value> = s
            .cameras
            .iter()
            .map(|c| {
                json!({"id": c.id, "name": c.name, "location": c.transform.translation, "rotation_deg": c.transform.euler_deg(), "focal_length_mm": c.focal_length_mm,
                    "sensor_height_mm": c.sensor_height_mm, "vertical_fov_deg": c.yfov().to_degrees(), "near_m": c.near_m, "exposure_ev": c.exposure_ev, "keyframes": c.keyframes.len()})
            })
            .collect();
        warnings.extend(s.mark_warning());
        let mut view = json!({
            "world_id": id, "name": s.name, "generation": r.generation, "units": "meter", "axes": "right_handed_y_up",
            "last_edit": {"label": s.label, "origin": s.origin, "at": s.created_at}, "can_undo": s.parent.is_some(), "can_redo": !r.redo.is_empty(),
            "environment": s.environment,
            "light": {"sun_elevation_deg": elevation, "sun_azimuth_deg": azimuth, "sun_irradiance_kw_m2": air.sun.irradiance, "sky_irradiance_kw_m2": air.light_source.irradiance_up()},
            "terrain": s.terrain, "roads": roads, "scatters": scatters, "nodes": nodes, "lights": s.lights, "cameras": cameras, "active_camera": s.active_camera, "warnings": warnings,
        });
        if keys {
            view["motions"] = s.motions();
        }
        if s.has_conditions() {
            view["weather"] = json!(s.weather);
            view["usage"] = json!(s.usage);
            view["impacts"] = json!(s.impacts);
            view["bodies"] = json!(s.bodies);
        }
        Ok(view)
    }

    pub fn probe_world(&self, store: &Store, id: &str, points: &[[f32; 2]]) -> Result<Value> {
        if points.is_empty() || points.len() > 1000 || !points.iter().flatten().all(|v| v.is_finite() && v.abs() <= 1.0e5) {
            return Err(KaiError::invalid("調べる点は 1〜1000 個の [x, z] で渡してください"));
        }
        let (_, s, _) = self.world(store, id)?;
        let land = self.land(store, &s)?;
        let half = s.terrain.as_ref().map(|t| t.size_m * 0.5);
        Ok(json!({"points": points.iter().map(|[x, z]| {
            let mut v = json!(land.ground.probe(*x, *z));
            v["x"] = json!(x);
            v["z"] = json!(z);
            v["road"] = json!(v["road"].as_u64().map(|i| s.roads[i as usize].id.clone()));
            v["inside_terrain"] = json!(half.is_some_and(|h| x.abs() <= h && z.abs() <= h));
            v
        }).collect::<Vec<_>>()}))
    }

    /// 界のレンダラーで 1 枚撮る。
    pub fn capture_world(&self, store: &Store, p: &CaptureParams) -> Result<(Value, Vec<u8>)> {
        let r = self.renderer.as_ref().ok_or_else(|| KaiError::new("unsupported", "この起動方法では描けません"))?;
        check_size(p.width, p.height)?;
        if p.time.is_some_and(|t| !(0.0..=86_400.0).contains(&t)) {
            return Err(KaiError::invalid("時刻が不正です"));
        }
        let (at, s) = Self::shot_world(store, &p.world_id)?;
        if p.base_generation.is_some_and(|g| g != at.generation) {
            return Err(KaiError::conflict("撮影前に世界が変わりました。構図を確認し直してください"));
        }
        let frame = self.frame(store, &s, p.time)?;
        let (view, name, camera) = match p.eye {
            Some(eye) => {
                let t = aim(eye, None, Some(p.look_at.ok_or_else(|| KaiError::invalid("eye には look_at が必要です"))?))?;
                (View { pose: t.matrix(), yfov: 40f32.to_radians(), near: 0.1, exposure_ev: s.environment.exposure_ev }, None, None)
            }
            None => {
                let c = s.camera(p.camera_id.as_deref())?;
                (c.view(p.time, s.environment.exposure_ev), Some(&c.name), Some(&c.id))
            }
        };
        let img =
            r.render_world(&WorldRequest { frame: &frame, view, width: p.width, height: p.height, quality: p.quality, linear: false })?;
        let path = self.write_new(store, "derived", &format!("world-{}.png", uuid::Uuid::new_v4().simple()), &img.png)?;
        let warnings: Vec<String> = frame.warnings.into_iter().chain(img.problems).collect();
        Ok((
            json!({"path": path, "width": p.width, "height": p.height, "renderer": "kai", "quality": p.quality, "world_id": p.world_id, "generation": at.generation, "camera": name, "camera_id":camera, "time":p.time, "stats": img.stats, "warnings": warnings}),
            img.png,
        ))
    }

    // ---- 出す・入れる ----

    /// 世界を 1 つの GLB にする。(中身, 揃えられなかったこと)
    fn world_glb(&self, frame: &Frame, cameras: &[ExportCamera]) -> Result<(Vec<u8>, Vec<String>)> {
        self.world_glb_named(frame, cameras, |b, i| if b.worlds.len() == 1 { b.name.clone() } else { format!("{} {}", b.name, i + 1) })
    }

    pub(crate) fn world_glb_named(
        &self,
        frame: &Frame,
        cameras: &[ExportCamera],
        mut name: impl FnMut(&Batch, usize) -> String,
    ) -> Result<(Vec<u8>, Vec<String>)> {
        check_glb_budget(&frame.batches, glb::MAX_BYTES)?;
        let models: Vec<Arc<Model>> = frame.batches.iter().map(|b| resolved(&b.model, &b.materials)).collect();
        let mut nodes = Vec::new();
        for (b, m) in frame.batches.iter().zip(&models) {
            for (i, w) in b.worlds.iter().enumerate() {
                let (scale, rotation, translation) = w.to_scale_rotation_translation();
                nodes.push(ExportNode {
                    name: name(b, i),
                    parent: None,
                    transform: Transform { translation: translation.to_array(), rotation: rotation.to_array(), scale: scale.to_array() },
                    model: Some(m),
                });
            }
        }
        let mut lost = Vec::new();
        // 回した上で縦横を変えた親子は、T・R・S だけでは表せない
        let skewed = frame.batches.iter().flat_map(|b| &b.worlds).any(|w| {
            let (s, r, t) = w.to_scale_rotation_translation();
            !Mat4::from_scale_rotation_translation(s, r, t)
                .abs_diff_eq(*w, 1.0e-3 * w.to_cols_array().iter().fold(1.0f32, |a, v| a.max(v.abs())))
        });
        if skewed {
            lost.push("斜めにゆがんだ配置は、近い位置・回転・拡大に直しました".into());
        }
        if models.iter().flat_map(|m| &m.parts).any(|p| p.material.transmission.is_some() || p.material.ior.is_some()) {
            lost.push("GLB は元の透過・屈折率の係数を保持します。界の世界は屈折せず、OPAQUE の透過をアルファ混合で近似します".into());
        }
        Ok((glb::write_with(&nodes, cameras)?, lost))
    }

    pub fn export_world(&self, store: &Store, id: &str, file: &str) -> Result<Value> {
        let (_, s, _) = self.world(store, id)?;
        let frame = self.frame(store, &s, None)?;
        let cameras: Vec<ExportCamera> = s
            .cameras
            .iter()
            .map(|c| ExportCamera {
                name: c.name.clone(),
                transform: Transform { scale: [1.0; 3], ..c.transform },
                yfov: c.yfov(),
                znear: c.near_m,
            })
            .collect();
        let (bytes, mut warnings) = self.world_glb(&frame, &cameras)?;
        warnings.extend(frame.warnings.iter().cloned());
        warnings.push("空・太陽・ライト・霞・露出・動きは GLB に入れていません".into());
        if s.has_conditions() {
            warnings.push("地形は変形前です。世界条件・用途・接触の跡と粒子は GLB に入りません".into());
        }
        if frame.instances + cameras.len() > glb::MAX_NODES {
            warnings.push(format!("置いた数が {} を超えるため、この GLB は界では読み戻せません", glb::MAX_NODES));
        }
        let path = self.write_new(store, "exports", file, &bytes)?;
        Ok(json!({"path": path, "bytes": bytes.len(), "instances": frame.instances, "cameras": cameras.len(), "warnings": warnings}))
    }

    /// `imports/` の HDRI か高さマップを、世界で使えるように登録する。
    pub fn import_resource(&self, store: &Store, rel: &str) -> Result<Value> {
        let path = store.path(rel)?;
        let meta = std::fs::metadata(&path).map_err(|_| KaiError::not_found(format!("{rel} がありません")))?;
        if !meta.is_file() || meta.len() > 512 * 1024 * 1024 {
            return Err(KaiError::new("limit_exceeded", "ファイルではないか、大きすぎます (上限 512 MiB)"));
        }
        let bytes = std::fs::read(&path)?;
        match path.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
            Some("hdr") => {
                let m = EnvMap::read_hdr(&bytes, MAX_HDRI)?;
                Ok(
                    json!({"resource": store.add_resource("hdr", &bytes)?, "kind": "hdri", "width": m.width, "height": m.height, "irradiance_up": m.irradiance_up()}),
                )
            }
            Some("png") => {
                let m = HeightMap::read(&bytes)?;
                Ok(json!({"resource": store.add_resource("png", &bytes)?, "kind": "height_map", "width": m.width, "height": m.height}))
            }
            _ => Err(KaiError::new("unsupported", "取り込めるのは HDRI (.hdr) と高さマップ (.png) です")),
        }
    }

    /// 別のプロジェクトのモデルを、1 つの版だけファイルごと複製する。元のプロジェクトは読むだけ。
    pub fn copy_asset(&self, store: &Store, edit: &Edit, from: &Store, asset_id: &str, revision: Option<&str>) -> Result<Created> {
        if let Some(done) = self.replayed(store, edit)? {
            return Ok(done);
        }
        let there = from.load()?;
        let asset = crate::service::find_asset(&there.state, asset_id)?;
        let rev = from.revision(revision.unwrap_or(&asset.current))?;
        if rev.asset_id != asset_id {
            return Err(KaiError::invalid("このモデルの版ではありません"));
        }
        // 読むときにハッシュを照合する。壊れた原本は広げない
        let files =
            rev.files.iter().map(|f| Ok((f.role, f.name.clone(), from.revision_file(&rev, f.role)?))).collect::<Result<Vec<_>>>()?;
        let mut provenance = rev.provenance.clone();
        provenance.job_id = None;
        provenance.params = json!({"copied_from": {"project_id": there.project.id, "project": there.project.name, "asset_id": asset_id, "revision_id": rev.id, "number": rev.number,
            "files": rev.files.iter().map(|f| json!({"name": f.name, "sha256": f.sha256})).collect::<Vec<_>>()}, "original": rev.provenance.params});
        let mut checks: Vec<Check> = rev.checks.iter().filter(|c| !c.id.starts_with("geometry.")).cloned().collect();
        checks.push(Check::new("copy.sha256", "複製元のファイルが記録と一致", true, format!("{} 個", files.len())));
        self.register(
            store,
            edit,
            Incoming {
                asset_id: None,
                base_revision: None,
                name: asset.name.clone(),
                note: format!("「{}」r{} から複製", there.project.name, rev.number),
                provenance,
                recipe: rev.recipe.clone(),
                files,
                model: from.load_model(&rev)?,
                solid: rev.solid.clone(),
                checks,
                warnings: rev.warnings.clone(),
                transform: Transform::default(),
            },
        )
    }

    // ---- Cycles との比較 ----

    pub fn render_world(&self, store: &Store, mut p: WorldRenderParams, opt: JobOptions) -> Result<Job> {
        p.check()?;
        p.head = None;
        if let Some(job) = opt.request_id.as_deref().map(|id| self.replayed_render(store, id, &p)).transpose()?.flatten() {
            return Ok(job);
        }
        let (r, s) = Self::shot_world(store, &p.world_id)?;
        check_world_base(p.base_generation, r.generation)?;
        let camera = s.camera(p.camera_id.as_deref())?;
        p.check_lens(camera, store.root(), 0)?;
        if p.lens.is_some() {
            p.base_generation = Some(r.generation);
        }
        p.camera_id = Some(camera.id.clone());
        p.head = Some(r.head);
        self.start_job(store, "blender", "world_render", json!(p), None, opt)
    }

    /// 同じ request_id の再送か。描く版は頼んだときに決まるので、比べるときは版を除く。
    fn replayed_render(&self, store: &Store, id: &str, p: &WorldRenderParams) -> Result<Option<Job>> {
        let Some(old) = store.requested_job("blender", "world_render", id)? else { return Ok(None) };
        let same = from_params::<WorldRenderParams>(&old.params).is_ok_and(|mut q| {
            q.head = None;
            if p.base_generation.is_none() && p.lens.is_some() {
                q.base_generation = None;
            }
            if p.camera_id.is_none() {
                q.camera_id = None;
            }
            json!(q) == json!(p)
        });
        if same {
            Ok(Some(old))
        } else {
            Err(KaiError::new("idempotency_mismatch", "同じ request_id で内容の違う依頼が届きました。新しい request_id を使ってください"))
        }
    }

    pub(crate) fn run_world_render(
        &self,
        store: &Store,
        install: &blender::Install,
        owner: &mut Owner,
        job: &Job,
        dir: &Path,
    ) -> Result<Value> {
        let result = self.make_world_render(store, install, owner, job, dir);
        for f in ["base.glb", "sky.hdr", "render.png", "linear.hdr"] {
            let _ = std::fs::remove_file(dir.join(f));
        }
        result
    }

    fn make_world_render(&self, store: &Store, install: &blender::Install, owner: &mut Owner, job: &Job, dir: &Path) -> Result<Value> {
        let begun = std::time::Instant::now();
        let p: WorldRenderParams = from_params(&job.params)?;
        p.check()?;
        let s = store.world_version(&p.world_id, p.head.as_ref().ok_or_else(|| KaiError::corrupt("描く版の記録がありません"))?)?;
        let camera = s.camera(p.camera_id.as_deref())?;
        p.check_lens(camera, dir, 0)?;
        let mut frame = if p.lens.is_some() {
            // 完成画は表示キャッシュを使わない。待機中に壊れた原本も再試行ごとに照合する。
            Kai::new(self.workspace.clone(), self.origin).collect_frame(store, &s, p.time, true)?
        } else {
            self.frame(store, &s, p.time)?
        };
        // Cycles の霞は体積の計算になり、同じ条件にできないので、両方で切る
        frame.haze = None;
        // 遠くの木も、Cycles に渡すのと同じ元の形で描いて比べる
        frame.batches.iter_mut().for_each(|b| b.far = None);
        let view = camera.view(p.time, s.environment.exposure_ev);
        owner.progress(Some(0.04), "世界を書き出しています");
        let (bytes, mut notes) = self.world_glb(&frame, &[])?;
        let sky = frame.atmosphere.light_source.write_hdr();
        p.check_lens(camera, dir, (sky.len() + bytes.len()) as u64)?;
        std::fs::write(dir.join("base.glb"), bytes)?;
        std::fs::write(dir.join("sky.hdr"), sky)?;
        let same_backdrop = Arc::ptr_eq(&frame.atmosphere.background, &frame.atmosphere.light_source);
        if !same_backdrop {
            notes.push("背景だけの HDRI は、Cycles では照明の空に置き換えています".into());
        }
        let sun = &frame.atmosphere.sun;
        let (_, rotation, translation) = view.pose.to_scale_rotation_translation();
        let request = json!({"mode": "world", "base": "base.glb", "sky": "sky.hdr", "width": p.width, "height": p.height, "samples": p.samples,
            "cpu": p.cpu, "lens": p.lens,
            "camera": {"location": translation.to_array(), "rotation": rotation.to_array(), "yfov": view.yfov, "near": view.near,
                "focal_length_mm": camera.focal_length_mm, "sensor_height_mm": camera.sensor_height_mm},
            "sun": {"direction": sun.direction, "irradiance": sun.irradiance, "angle": kai_geom::sky::SUN_RADIUS * 2.0},
            "lights": frame.lights, "exposure_ev": view.exposure_ev});
        let (cancel, stop) = (dir.join("cancel"), self.stopping.clone());
        let report = blender::run_worker(
            install,
            dir,
            &request,
            RENDER_TIMEOUT,
            |x, m| owner.progress(x.map(|x| 0.05 + x * 0.85), m),
            || cancel.exists() || stop.load(std::sync::atomic::Ordering::Relaxed),
        )?;
        if let Some(lens) = p.lens {
            if s.environment.haze.is_some() {
                notes.push("空気遠近感の霞は、Cycles では再現していません".into());
            }
            let png = p.read_still(&store.path(&format!("jobs/{}/render.png", job.id))?)?;
            if owner.cancelled() || stop.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(KaiError::new("cancelled", "中止しました"));
            }
            let path = self.write_new(store, "exports", &format!("cycles-{}.png", &job.id[4..]), &png)?;
            owner.job.warnings = report.warnings.into_iter().chain(notes).chain(frame.warnings).collect();
            return Ok(json!({
                "path": path, "sha256": sha256(&png), "bytes": png.len(), "width": p.width, "height": p.height,
                "device": report.device, "world_id": p.world_id, "generation": p.base_generation, "head": p.head,
                "png_bits_per_channel": png[24],
                "camera_id": camera.id, "camera": request["camera"], "time": p.time, "lens": lens,
                "exposure_ev": view.exposure_ev, "samples": p.samples, "elapsed_ms": begun.elapsed().as_millis()
            }));
        }
        let read = |f: &str| std::fs::read(dir.join(f)).map_err(|_| KaiError::new("engine_failed", "レンダリング画像がありません"));
        let (png, linear) = (read("render.png")?, read("linear.hdr")?);
        let short = &job.id[4..];
        let path = self.write_new(store, "derived", &format!("cycles-{short}.png"), &png)?;
        let mut out = json!({"path": path, "device": report.device, "world_id": p.world_id, "camera_id": camera.id, "exposure_ev": view.exposure_ev, "samples": p.samples,
            "same": ["形状と配置", "材質とテクスチャ", "空の全周画像", "太陽の向きと放射照度", "カメラ", "露出", "色の変換 (Khronos PBR Neutral)"]});
        if let Some(r) = &self.renderer {
            owner.progress(Some(0.92), "界でも同じ条件で描いて比べています");
            let img = r.render_world(&WorldRequest {
                frame: &frame,
                view,
                width: p.width,
                height: p.height,
                quality: Quality::High,
                linear: true,
            })?;
            out["kai_path"] = json!(self.write_new(store, "derived", &format!("kai-{short}.png"), &img.png)?);
            out["kai_stats"] = img.stats;
            notes.extend(img.problems);
            let theirs = kai_geom::sky::read_hdr_pixels(&linear)?;
            let ours = img.linear.unwrap_or_default();
            let d = compare::difference(&ours, &theirs.2, theirs.0)
                .ok_or_else(|| KaiError::new("engine_failed", "Cycles の画像の大きさが合いません"))?;
            out["difference"] = json!(d);
            out["difference_note"] = json!("a が界、b が Cycles。露出前の線形の輝度。EV の 1 は 2 倍の違い");
            out["not_same"] = json!([
                "間接光: 界は環境光と AO の近似、Cycles は経路追跡",
                "ガラス: 界は屈折しない",
                "点・スポット光の影: 界は発光中の先頭 8 灯に深度画像を使う。半透明の影・面光源の半影は含まない",
                "霞: 両方で切った"
            ]);
        }
        owner.job.warnings = report.warnings.into_iter().chain(notes).chain(frame.warnings).collect();
        Ok(out)
    }
}

pub(crate) fn check_size(w: u32, h: u32) -> Result<()> {
    if !(64..=4096).contains(&w) || !(64..=4096).contains(&h) {
        return Err(KaiError::invalid("画像は 64〜4096 px で指定してください"));
    }
    Ok(())
}

fn check_world_base(base: Option<u64>, now: u64) -> Result<()> {
    match base {
        Some(b) if b != now => Err(KaiError::conflict(format!(
            "この世界に、ほかの編集が先に入りました (見ていた世代 {b}、今の世代 {now})。読み直してからやり直してください"
        ))),
        _ => Ok(()),
    }
}

fn aim(location: [f32; 3], rotation_deg: Option<[f32; 3]>, target: Option<[f32; 3]>) -> Result<Transform> {
    let mut t = Transform { translation: location, ..Default::default() };
    match (rotation_deg, target) {
        (Some(_), Some(_)) => return Err(KaiError::invalid("rotation_deg と look_at は、どちらか一方だけを指定してください")),
        (Some(r), None) => t.set_euler_deg(r),
        (None, Some(p)) => {
            t.rotation =
                look_at(location.into(), p.into()).ok_or_else(|| KaiError::invalid("カメラの位置と look_at が同じです"))?.to_array();
        }
        (None, None) => {}
    }
    t.check()?;
    Ok(t)
}

fn key_pose(base: Transform, k: &KeyArg) -> Transform {
    let mut t = Transform { translation: k.location, ..base };
    if let Some(r) = k.rotation_deg {
        t.set_euler_deg(r);
    }
    if let Some(s) = k.scale {
        t.scale = s;
    }
    t
}

/// 親までの変換。親が動いていると、付け替えた後に同じ動きを保てないので断る。
fn still_parent(nodes: &[Node], n: Option<&Node>) -> Result<Mat4> {
    let Some(parent) = n.and_then(|n| n.parent.as_deref()) else { return Ok(Mat4::IDENTITY) };
    let (mut cur, mut left) = (Some(parent), nodes.len());
    while let Some(p) = cur.and_then(|p| nodes.iter().find(|n| n.id == p)) {
        if !p.keyframes.is_empty() {
            return Err(KaiError::new(
                "unsupported",
                format!("動きの付いた「{}」の中の物は、動きを保ったまままとめ直せません。先に動きを消してください", p.name),
            ));
        }
        if left == 0 {
            break;
        }
        left -= 1;
        cur = p.parent.as_deref();
    }
    Ok(world_matrix(nodes, parent, None))
}

/// 親を付け替えても見えている位置と動きが変わらないよう、`m` を先に掛けた変換に直す。
fn reframe(n: &mut Node, m: Mat4) -> Result<()> {
    let name = n.name.clone();
    let turn = |t: &mut Transform| -> Result<()> {
        // ただの移動なら、回転と拡大に丸めの誤差を入れない
        if m.abs_diff_eq(Mat4::from_translation(m.w_axis.truncate()), 0.0) {
            t.translation = (Vec3::from(t.translation) + m.w_axis.truncate()).to_array();
            return Ok(());
        }
        let want = m * t.matrix();
        let (scale, rotation, translation) = want.to_scale_rotation_translation();
        let made = Transform { translation: translation.to_array(), rotation: rotation.to_array(), scale: scale.to_array() };
        let size = want.to_cols_array().iter().fold(1.0f32, |a, v| a.max(v.abs()));
        if !made.matrix().abs_diff_eq(want, 1.0e-4 * size) {
            return Err(KaiError::new(
                "unsupported",
                format!(
                    "「{name}」は、親の縦横の拡大率が違うためゆがんでいます。位置を保って付け替えられないので、先に親の拡大率を揃えてください"
                ),
            ));
        }
        *t = made;
        Ok(())
    };
    turn(&mut n.transform)?;
    n.keyframes.iter_mut().try_for_each(|k| turn(&mut k.transform))
}

fn upsert<T>(
    list: &mut Vec<T>,
    id: Option<String>,
    prefix: &str,
    make: impl FnOnce(String) -> T,
    get: impl Fn(&T) -> &String,
) -> Result<String> {
    match id {
        Some(id) => {
            let at = list.iter().position(|x| *get(x) == id).ok_or_else(|| KaiError::not_found(format!("{id} がありません")))?;
            list[at] = make(id.clone());
            Ok(id)
        }
        None => {
            let id = new_id(prefix);
            list.push(make(id.clone()));
            Ok(id)
        }
    }
}

/// resolved と glb::write_with で実際に別々の配列を持つ分だけ、複製に入る前に数える。
fn check_glb_budget(batches: &[Batch], mut remaining: usize) -> Result<()> {
    use std::collections::HashSet;
    use std::mem::size_of_val;
    let mut models = HashSet::new();
    let mut images = HashSet::new();
    let mut charge = |bytes| {
        remaining = remaining.checked_sub(bytes).ok_or_else(|| {
            KaiError::new("limit_exceeded", "GLB の形状と画像が 512 MiB を超えます。世界を分けるか材質を共有してください")
        })?;
        Ok::<_, KaiError>(())
    };
    for b in batches {
        if b.materials.is_empty() && !models.insert(Arc::as_ptr(&b.model)) {
            continue;
        }
        for part in &b.model.parts {
            let m = &part.mesh;
            charge(size_of_val(m.positions.as_slice()))?;
            charge(size_of_val(m.normals.as_slice()))?;
            charge(size_of_val(m.uvs.as_slice()))?;
            charge(size_of_val(m.uvs1.as_slice()))?;
            charge(size_of_val(m.indices.as_slice()))?;
            for t in part.textures.all().into_iter().flatten() {
                if images.insert(Arc::as_ptr(&t.image)) {
                    charge(t.image.encoded.as_ref().map_or(t.image.rgba.len(), |(_, bytes)| bytes.len()))?;
                }
            }
        }
    }
    Ok(())
}

/// 材質の差し替えを反映したモデル。差し替えが無ければ同じものを返す。
fn resolved(m: &Arc<Model>, materials: &[Material]) -> Arc<Model> {
    if materials.is_empty() {
        return m.clone();
    }
    let mut out = (**m).clone();
    for p in &mut out.parts {
        if let Some(x) = materials.iter().find(|x| x.name == p.material.name) {
            p.material = x.clone();
        }
    }
    Arc::new(out)
}

impl Frame {
    fn next_id() -> u64 {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    /// ノードを仮に動かす (画面でドラッグしている間)。保存はしない。
    pub fn preview_move(&mut self, moved: &std::collections::HashMap<String, Mat4>) {
        for b in &mut self.batches {
            for (w, o) in b.worlds.iter_mut().zip(&b.owners) {
                if let Some(m) = moved.get(o) {
                    *w = *m;
                }
            }
        }
        self.id = Self::next_id();
    }

    /// 置いたものを囲む箱。地形は含めない。
    pub fn bounds(&self) -> Option<Bounds> {
        let each = self.batches.iter().filter(|b| !b.is_particle() && !b.owners.iter().all(String::is_empty));
        each.flat_map(|b| {
            let base = kai_geom::measure::model_bounds(&b.model, Mat4::IDENTITY);
            b.worlds.iter().filter_map(move |w| {
                let c = base?.corners().map(|c| w.transform_point3(c));
                Some(Bounds {
                    min: c.iter().fold(Vec3::MAX, |a, v| a.min(*v)).to_array(),
                    max: c.iter().fold(Vec3::MIN, |a, v| a.max(*v)).to_array(),
                })
            })
        })
        .fold(None, |a, b| Some(Bounds::union(a, b)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kai_geom::{Image, Primitive, Texture};

    #[test]
    fn glb_budget_counts_material_copies_but_shares_meshes_and_images() {
        let mut parts = Primitive::Plane { size: [1.; 2] }.parts(&Material::default()).unwrap();
        parts[0].textures.base_color = Some(Texture::new(Arc::new(Image::new(1, 1, vec![255; 4]))));
        let shared = Batch {
            key: "plane".into(),
            name: "壁".into(),
            model: Arc::new(Model { parts, warnings: vec![] }),
            worlds: vec![Mat4::IDENTITY; 10],
            owners: vec![String::new(); 10],
            materials: vec![],
            far: None,
        };
        let mesh = 4 * (12 + 12 + 8) + 6 * 4;
        let mut batches = [shared.clone(), shared];
        check_glb_budget(&batches, mesh + 4).unwrap();
        batches[0].materials.push(Material::default());
        assert_eq!(check_glb_budget(&batches, mesh * 2 + 3).unwrap_err().code, "limit_exceeded");
        check_glb_budget(&batches, mesh * 2 + 4).unwrap();
    }
}
