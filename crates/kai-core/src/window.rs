//! 窓: 世界の全周の画像を、1 つの HTML にまとめる (ADR 0021、CONTRACTS §16)。
//! 位置も方位も入れない。入れるのは、見える画像と名前だけ。

use crate::relay::Peer;
use crate::review::{MAX_HTML, base64, inert};
use crate::store::{Store, valid_id, write_atomic};
use crate::world::{Frame, View};
use crate::{KaiError, Result};
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const PAGE: &str = include_str!("../assets/window.html");
/// 1 つの窓に入れる場所の数
pub const MAX_PLACES: usize = 8;
/// 1 面の大きさ。収まらなければ、次の大きさで描き直す
const SIZES: [u32; 4] = [1536, 1024, 768, 512];

pub struct PanoramaRequest<'a> {
    pub frame: &'a Frame,
    /// 場所ごとのカメラ
    pub views: &'a [View],
    /// 1 面の 1 辺
    pub size: u32,
}

/// 1 か所の全周。どれも JPEG。
pub struct Panorama {
    /// `faces` の順の 6 面
    pub faces: Vec<Vec<u8>>,
    /// カメラから見た平らな 1 枚
    pub flat: Vec<u8>,
}

/// カメラの場所に立って、上下左右前後を見る 6 つの姿勢。カメラの方位を正面 (-Z) とする。
/// 並びは GPU の立方体の面 (+X, -X, +Y, -Y, +Z, -Z)。左右の向きが GPU の決まりと逆なので、前後を入れ替えてある。
pub fn faces(pose: Mat4) -> [Mat4; 6] {
    let (up, ahead, eye) = (pose.y_axis.truncate(), -pose.z_axis.truncate(), pose.w_axis.truncate());
    let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z).try_normalize();
    // 真下か真上を向くカメラでは、画面の上の向きを方位にする
    let front = if ahead.y.abs() < 0.999 { flat(ahead) } else { flat(up * -ahead.y.signum()) }.unwrap_or(Vec3::NEG_Z);
    let right = front.cross(Vec3::Y);
    [(right, Vec3::Y), (-right, Vec3::Y), (Vec3::Y, -front), (Vec3::NEG_Y, front), (front, Vec3::Y), (-front, Vec3::Y)]
        .map(|(f, u)| Mat4::from_cols(f.cross(u).extend(0.0), u.extend(0.0), (-f).extend(0.0), eye.extend(1.0)))
}

/// カメラが向いている上下の角度 (度)。上が正。
fn pitch(v: &View) -> f32 {
    (-v.pose.z_axis.y).clamp(-1.0, 1.0).asin().to_degrees().round()
}

/// 同じ依頼の送り直しで中身が変わらないよう、描いた時刻は入れない。
fn page(project: &str, world: &str, places: &[(String, View)], drawn: &[Panorama]) -> String {
    let url = |b: &Vec<u8>| format!("data:image/jpeg;base64,{}", base64(b));
    let places: Vec<Value> = places
        .iter()
        .zip(drawn)
        .map(|((name, v), p)| json!({"name": name, "pitch": pitch(v), "flat": url(&p.flat), "faces": p.faces.iter().map(url).collect::<Vec<_>>()}))
        .collect();
    PAGE.replacen("/*KAI_DATA*/", &inert(&json!({"project": project, "world": world, "places": places})), 1)
}

/// 上限に収まる大きさで描いて、(HTML, 最初の場所の平らな画像) を返す。
pub fn html(
    project: &str,
    world: &str,
    places: &[(String, View)],
    draw: impl Fn(&[View], u32) -> Result<Vec<Panorama>>,
) -> Result<(String, Vec<u8>)> {
    let views: Vec<View> = places.iter().map(|p| p.1).collect();
    for size in SIZES.into_iter().skip(usize::from(places.len() > 3)) {
        let mut drawn = draw(&views, size)?;
        if drawn.len() != places.len() || drawn.iter().any(|p| p.faces.len() != 6) {
            return Err(KaiError::new("internal", "全周の画像が揃っていません"));
        }
        let page = page(project, world, places, &drawn);
        if page.len() <= MAX_HTML {
            return Ok((page, std::mem::take(&mut drawn[0].flat)));
        }
    }
    Err(KaiError::new("limit_exceeded", "全周の画像が上限の 15 MB に収まりません。撮影用カメラを減らしてください"))
}

/// 欠けた世界を、完成したものとして届けない。
pub(crate) fn complete(frame: &Frame) -> Result<()> {
    match frame.warnings.iter().find(|w| w.contains("を表示できません")) {
        Some(w) => Err(KaiError::new("incomplete", format!("描けないものがあるので、送りませんでした: {w}"))),
        None => Ok(()),
    }
}

/// 窓に出したときの世代と、場所の番号ごとのカメラ (CONTRACTS §19)。PC の作品のフォルダにだけ残す。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shown {
    pub format: String,
    pub version: u32,
    pub shelf_id: String,
    pub world_id: String,
    pub generation: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<crate::model::HeadRef>,
    pub cameras: Vec<String>,
}
impl Shown {
    pub fn new(shelf_id: &str, at: &crate::model::WorldRef, cameras: Vec<String>) -> Self {
        Self {
            format: "kai.window".into(),
            version: 2,
            shelf_id: shelf_id.into(),
            world_id: at.id.clone(),
            generation: at.generation,
            head: Some(at.head.clone()),
            cameras,
        }
    }
}

impl Store {
    fn window_file(&self, shelf_id: &str) -> Result<std::path::PathBuf> {
        if !valid_id(shelf_id, "shf") {
            return Err(KaiError::invalid("棚の ID の形式が不正です"));
        }
        self.path(&format!("windows/{shelf_id}.json"))
    }
    /// 同じ送信の送り直しでは、同じ中身になる。
    pub(crate) fn keep_window(&self, w: &Shown) -> Result<()> {
        let (file, bytes) = (self.window_file(&w.shelf_id)?, serde_json::to_vec_pretty(w).expect("json"));
        if std::fs::read(&file).is_ok_and(|b| b == bytes) {
            return Ok(());
        }
        std::fs::create_dir_all(self.path("windows")?)?;
        write_atomic(&file, &bytes)
    }
    /// この作品から出した窓の記録。無ければ None。
    pub fn window(&self, shelf_id: &str) -> Result<Option<Shown>> {
        let Ok(bytes) = std::fs::read(self.window_file(shelf_id)?) else { return Ok(None) };
        let w: Option<Shown> = serde_json::from_slice(&bytes).ok();
        w.filter(|w| w.format == "kai.window" && matches!((w.version, &w.head), (1, None) | (2, Some(_))) && w.shelf_id == shelf_id)
            .map(Some)
            .ok_or_else(|| KaiError::corrupt("窓の記録が壊れています。もう一度「スマホの窓に出す」と直ります"))
    }
}

/// 預かり先が窓を置けるか。描く前に確かめる。
pub(crate) fn accepted(p: &Peer) -> Result<()> {
    let s = p.get("state")?;
    if s["window"] != true {
        return Err(KaiError::new("unsupported", "預かり先が古く、窓に対応していません。cloud/ を配置し直してください"));
    }
    if s["shelf_ready"] != true {
        return Err(KaiError::new("unavailable", "棚の置き場所 (R2) がまだ用意されていません"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Integrity: INV-018
    #[test]
    fn the_window_faces_the_way_the_camera_does_and_covers_every_direction() {
        for (from, to) in [([3.0, 2.0, 5.0], [0.0, 1.0, 0.0]), ([0.0, 9.0, 0.0], [0.0, 0.0, 0.0]), ([1.0, 1.0, 1.0], [-4.0, 3.0, 9.0])] {
            let (from, to) = (Vec3::from(from), Vec3::from(to));
            let pose = Mat4::from_rotation_translation(crate::world::look_at(from, to).unwrap(), from);
            let f = faces(pose);
            let ahead = |m: &Mat4| -m.z_axis.truncate();
            for m in &f {
                assert!((m.determinant() - 1.0).abs() < 1e-5 && (m.w_axis.truncate() - from).length() < 1e-6, "右手系で、同じ場所に立つ");
            }
            // 向かい合う面は逆を向き、5 番目が正面
            for k in [0, 2, 4] {
                assert!((ahead(&f[k]) + ahead(&f[k + 1])).length() < 1e-5);
            }
            let (want, front) = ((to - from) * Vec3::new(1.0, 0.0, 1.0), ahead(&f[4]));
            assert!(front.y.abs() < 1e-6 && (want.length() < 1e-3 || want.normalize().dot(front) > 0.9999), "{front}");
            assert!((front.cross(Vec3::Y) - ahead(&f[0])).length() < 1e-5, "最初の面は右");
            // 真上の絵の下と、真下の絵の上が、正面につながる
            assert!((f[2].y_axis.truncate() + front).length() < 1e-5 && (f[3].y_axis.truncate() - front).length() < 1e-5);
        }
    }

    #[test]
    fn too_large_pictures_are_drawn_again_smaller() {
        let v = View { pose: Mat4::IDENTITY, yfov: 1.0, near: 0.1, exposure_ev: 0.0 };
        let sizes = std::cell::RefCell::new(vec![]);
        let run = |n: usize, bytes: fn(u32) -> usize| {
            sizes.borrow_mut().clear();
            let places: Vec<_> = (0..n).map(|i| (format!("場所 {i}"), v)).collect();
            html("作品", "世界", &places, |v, s| {
                sizes.borrow_mut().push(s);
                Ok(v.iter().map(|_| Panorama { faces: vec![vec![0; bytes(s)]; 6], flat: vec![1] }).collect())
            })
        };
        assert!(run(1, |_| 9).is_ok() && *sizes.borrow() == [1536]);
        assert!(run(4, |_| 9).is_ok() && *sizes.borrow() == [1024]);
        assert!(run(2, |s| (s * s) as usize / 2).is_ok() && *sizes.borrow() == [1536, 1024]);
        assert_eq!(run(1, |_| 3_000_000).unwrap_err().code, "limit_exceeded");
    }
}
