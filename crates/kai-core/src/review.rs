//! スマホのレビュー: 通信しない HTML の書き出しと、返事の受け取り (ADR 0009、CONTRACTS §8)。

use crate::model::Revision;
use crate::store::{Store, sha256, write_atomic};
use crate::{KaiError, Result, time};
use kai_geom::Model;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const PAGE: &str = include_str!("../assets/review.html");
/// 自前の受け渡し先から配るときだけ、画面の本体に足す
const SEND: &str = include_str!("../assets/review-send.js");
const SEND_AT: &str = "/*KAI_SEND*/";
pub const MAX_HTML: usize = 15 * 1024 * 1024;
const MAX_REPLY: usize = 256 * 1024;
/// 返事と一緒に貼られる、会話の前後の文のために残す分
const PASTE_MARGIN: usize = 4 * 1024;
const MAX_COMMENTS: usize = 200;
const MAX_TEXT: usize = 2000;

pub struct Entry<'a> {
    pub revision: &'a Revision,
    pub model: &'a Model,
    /// 全周を撮った WebP
    pub frames: Vec<Vec<u8>>,
    /// 最初の 1 枚を撮った向き (度)
    pub yaw_deg: f32,
}

/// 頂点 16 バイト (位置 f32×3、法線 snorm8×4) と u32 のインデックスを、部品ごとに並べる。
fn pack(model: &Model) -> (Vec<u8>, Vec<Value>) {
    let mut bytes = Vec::new();
    let mut parts = Vec::new();
    for p in &model.parts {
        let m = &p.mesh;
        if m.indices.is_empty() {
            continue;
        }
        let mut material = json!(p.material);
        for k in ["alpha_mode", "clearcoat", "clearcoat_roughness"] {
            // スマホの描画は使わない。前に書き出したレビューの指紋を変えないためにも省く
            material.as_object_mut().expect("object").remove(k);
        }
        parts.push(json!({"at": bytes.len(), "vertices": m.positions.len(), "indices": m.indices.len(), "material": material}));
        for (v, n) in m.positions.iter().zip(&m.normals) {
            v.iter().for_each(|x| bytes.extend(x.to_le_bytes()));
            bytes.extend(n.map(|x| ((x.clamp(-1.0, 1.0) * 127.0).round() as i8) as u8));
            bytes.push(0);
        }
        m.indices.iter().for_each(|i| bytes.extend(i.to_le_bytes()));
    }
    (bytes, parts)
}

/// 形状と材質の指紋。原本の形式に関係なく、見えている形が同じかを確かめる。
pub fn fingerprint(model: &Model) -> String {
    let (mut bytes, parts) = pack(model);
    bytes.extend(json!(parts).to_string().as_bytes());
    sha256(&bytes)
}

/// 表示専用。版 1 の指紋用の pack には混ぜない。
fn preview(model: &Model) -> (Vec<u8>, Vec<Value>) {
    let (bytes, mut parts) = pack(model);
    for (part, data) in model.parts.iter().filter(|p| !p.mesh.indices.is_empty()).zip(&mut parts) {
        if let Some(optics) = part.material.preview_glass()
            && let Some(bounds) = kai_geom::measure::bounds_of(&part.mesh, glam::Mat4::IDENTITY)
        {
            data["glass"] = json!({"optics": optics, "center": bounds.center().to_array()});
        }
    }
    (bytes, parts)
}

/// `<script>` の中に置いても、文字のまま扱われる JSON。
pub(crate) fn inert(v: &Value) -> String {
    v.to_string().replace('<', "\\u003c").replace('>', "\\u003e").replace('&', "\\u0026")
}

pub fn html(project: &str, entries: &[Entry], shader: &str) -> Result<String> {
    let revisions: Vec<Value> = entries
        .iter()
        .map(|e| {
            let (r, m) = (e.revision, &e.revision.measurement);
            let (bytes, parts) = preview(e.model);
            let b = m.bounds.unwrap_or(kai_geom::Bounds { min: [0.0; 3], max: [0.0; 3] });
            json!({
                "id": r.id, "number": r.number, "note": r.note, "fingerprint": fingerprint(e.model),
                "engine": format!("{} {}", r.provenance.engine, r.provenance.engine_version),
                "status": r.status, "warnings": r.warnings,
                // 詳しい中身 (detail) は PC の界で見る
                "checks": r.checks.iter().map(|c| json!({"title": c.title, "status": c.status})).collect::<Vec<_>>(),
                "size": m.size, "min": b.min, "max": b.max, "triangles": m.triangles, "area": m.area,
                "volume": r.solid.as_ref().map(|s| s.volume).or(m.volume),
                "parts": parts, "geometry": base64(&bytes), "yaw": e.yaw_deg,
                "frames": e.frames.iter().map(|f| format!("data:image/webp;base64,{}", base64(f))).collect::<Vec<_>>(),
            })
        })
        .collect();
    let page = PAGE.replacen("/*KAI_SHADER*/", &inert(&json!(shader)), 1).replacen(
        "/*KAI_DATA*/",
        &inert(&json!({"project": project, "revisions": revisions, "limits": {"comments": MAX_COMMENTS, "text": MAX_TEXT, "bytes": MAX_REPLY - PASTE_MARGIN}})),
        1,
    );
    if page.len() > MAX_HTML {
        return Err(KaiError::new(
            "limit_exceeded",
            format!(
                "書き出しが {} MB になり、上限の 15 MB を超えます。frames か width / height を減らしてください",
                page.len() / 1_000_000
            ),
        ));
    }
    Ok(page)
}

/// 書き出した HTML を、自前の受け渡し先から配る形にする。返事を同じ宛先へ送ることだけを許す (CONTRACTS §9)。
pub fn for_relay(html: &str) -> Option<String> {
    // 印は画面の本体にある最後のもの。その前の data に同じ文字があっても、文字のまま残る
    let (head, tail) = html.rsplit_once(SEND_AT)?;
    let csp = "base-uri 'none'";
    head.contains(csp).then(|| format!("{}{SEND}{tail}", head.replacen(csp, &format!("connect-src 'self'; {csp}"), 1)))
}

pub fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            o.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    o
}

// ---- 返事 ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Accept,
    Revise,
    Hold,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: [f32; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comment {
    pub text: String,
    /// モデルの座標 (m)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<View>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub format: String,
    pub version: u32,
    pub revision_id: String,
    pub fingerprint: String,
    pub verdict: Verdict,
    pub comments: Vec<Comment>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Review {
    pub id: String,
    pub received_at: String,
    /// ui / mcp / cli
    pub origin: String,
    pub reply: Reply,
}

/// 貼り付けた文字から返事を読む。前後に会話の文が付いていてもよい。
pub fn parse(text: &str) -> Result<Reply> {
    if text.len() > MAX_REPLY {
        return Err(KaiError::new("limit_exceeded", "返事が大きすぎます (上限 256 KiB)"));
    }
    let bad = || KaiError::invalid("界のレビューの返事が見つかりません。スマホの「返事をコピー」の文字を、そのまま貼ってください");
    let (a, b) = (text.find('{').ok_or_else(bad)?, text.rfind('}').ok_or_else(bad)?);
    let r: Reply = serde_json::from_str(text.get(a..=b).ok_or_else(bad)?).map_err(|_| bad())?;
    if r.format != "kai.review" || r.version != 1 {
        return Err(KaiError::new("unsupported", "この返事の形式には未対応です"));
    }
    let finite = |v: &[f32]| v.iter().all(|x| x.is_finite() && x.abs() <= 1.0e7);
    let ok = r.comments.len() <= MAX_COMMENTS
        && r.created_at.len() <= 40
        && r.comments.iter().all(|c| {
            !c.text.trim().is_empty()
                && c.text.chars().count() <= MAX_TEXT
                && c.position.is_none_or(|p| finite(&p))
                && c.view.as_ref().is_none_or(|v| finite(&[v.yaw, v.pitch, v.distance]) && finite(&v.target))
        });
    if ok { Ok(r) } else { Err(KaiError::invalid("返事のコメントが空か、多すぎるか、位置の値が不正です")) }
}

impl Store {
    /// 返事を残す。同じ内容は 1 件にまとまる。作品は変えない。
    pub(crate) fn add_review(&self, reply: Reply, origin: &str) -> Result<Review> {
        let body = serde_json::to_string(&reply).map_err(|e| KaiError::new("internal", e.to_string()))?;
        let id = format!("rvw_{}", &sha256(body.as_bytes())[..32]);
        let path = self.path(&format!("reviews/{id}.json"))?;
        if let Ok(b) = std::fs::read(&path) {
            return serde_json::from_slice(&b).map_err(|e| KaiError::corrupt(e.to_string()));
        }
        let review = Review { id, received_at: time::now(), origin: origin.into(), reply };
        write_atomic(&path, &serde_json::to_vec_pretty(&review).map_err(|e| KaiError::new("internal", e.to_string()))?)?;
        Ok(review)
    }

    pub fn reviews(&self) -> Result<Vec<Review>> {
        let mut out: Vec<Review> = Vec::new();
        for e in std::fs::read_dir(self.path("reviews")?)? {
            let name = e?.file_name().to_string_lossy().into_owned();
            if name.starts_with("rvw_")
                && let Ok(b) = std::fs::read(self.path(&format!("reviews/{name}"))?)
                && let Ok(r) = serde_json::from_slice(&b)
            {
                out.push(r);
            }
        }
        out.sort_by(|a, b| a.received_at.cmp(&b.received_at).then(a.id.cmp(&b.id)));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_vectors() {
        for (a, b) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(super::base64(a.as_bytes()), b);
        }
    }
}

// Integrity: INV-005
#[test]
fn review_glass_keeps_the_v1_fingerprint() {
    use kai_geom::{AlphaMode, Material, Primitive};
    let mut model = Model { parts: Primitive::Box { size: [1.0; 3] }.parts(&Material::default()).unwrap(), ..Default::default() };
    let first = model.parts[0].clone();
    model.parts.insert(0, first.clone());
    model.parts[0].mesh.indices.clear();
    model.parts.push(first);
    let legacy = fingerprint(&model);
    let (bytes, plain) = pack(&model);
    assert_eq!(preview(&model).1, plain);
    model.parts[1].material.transmission = Some(1.0);
    model.parts[1].material.ior = Some(1.37);
    let (geometry, mut parts) = preview(&model);
    assert_eq!(geometry, bytes);
    assert_eq!(fingerprint(&model), legacy);
    assert_eq!(parts.len(), 2);
    let glass = parts[0].as_object_mut().unwrap().remove("glass").unwrap();
    assert_eq!(glass["center"], json!([0.0, 0.0, 0.0]));
    assert!((glass["optics"][0].as_f64().unwrap() - 0.18).abs() < 1e-6);
    assert_eq!(glass["optics"][1], 1.0);
    assert_eq!(parts, plain);
    for mode in [AlphaMode::Blend, AlphaMode::Mask] {
        model.parts[1].material.alpha_mode = mode;
        assert_eq!(preview(&model).1, plain);
    }
    model.parts[1].material.base_color[0] = 0.123;
    assert_ne!(fingerprint(&model), legacy);
}
