//! GLB のローカル回転だけを取り出す。識別は animation と node の組 (ADR 0046)。
use crate::{Ease, GeomError, Keyframe, Transform, glb};
use glam::Quat;
use gltf::accessor::{DataType, Dimensions};
use gltf::animation::{Channel, Interpolation, Property, util::ReadOutputs};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub struct RotationClip {
    pub animation: usize,
    pub node: usize,
    pub name: String,
    pub target: String,
    pub keys: Vec<Keyframe>,
}

fn bad(s: &str) -> GeomError {
    GeomError::new("invalid_file", s)
}
fn limit(s: &str) -> GeomError {
    GeomError::new("limit_exceeded", s)
}

fn label(name: Option<&str>, kind: &str, i: usize) -> Result<String, GeomError> {
    match name {
        Some(s) if s.len() > 256 => Err(limit("アニメーション名かノード名が 256 バイトを超えています")),
        Some(s) if !s.trim().is_empty() => Ok(s.into()),
        _ => Ok(format!("{kind}_{i}")),
    }
}

/// 回転だけを元の秒で返す。位置・拡大・親・スキン・モーフを合成しない。
pub fn read(bytes: &[u8]) -> Result<Vec<RotationClip>, GeomError> {
    if bytes.len() > glb::MAX_BYTES {
        return Err(limit("GLB が 512 MiB を超えています"));
    }
    if bytes.len() < 20 || !bytes.starts_with(b"glTF") || bytes[8..12] != (bytes.len() as u32).to_le_bytes() {
        return Err(bad("GLB の識別子かサイズが不正です"));
    }
    std::panic::catch_unwind(|| extract(bytes)).unwrap_or_else(|_| Err(bad("GLB の内部構造が壊れています")))
}

fn extract(bytes: &[u8]) -> Result<Vec<RotationClip>, GeomError> {
    // BIN は借用する。短い空オブジェクトの大量展開も、構文解析に入る前に制限する。
    let glb = gltf::binary::Glb::from_slice(bytes).map_err(|_| bad("GLB を解析できません"))?;
    let blob = glb.bin.as_deref().unwrap_or_default();
    if glb.json.len() > 8 << 20 || glb.json.iter().filter(|v| matches!(v, b'{' | b'[' | b',')).count() > 250_000 {
        return Err(limit("GLB の JSON が大きすぎるか、要素が多すぎます"));
    }
    let size = 20 + glb.json.len() + glb.bin.as_ref().map_or(0, |b| 8 + b.len());
    if size != bytes.len() || !glb.json.len().is_multiple_of(4) || !blob.len().is_multiple_of(4) {
        return Err(bad("GLB のチャンクの長さが不正です"));
    }
    let root = gltf::json::Root::from_slice(&glb.json).map_err(|_| bad("GLB の JSON が不正です"))?;
    if root.asset.version != "2.0" || root.buffers.len() != usize::from(glb.bin.is_some()) {
        return Err(bad("GLB 2.0 の内部バッファが必要です"));
    }
    // gltf::Image::source は両方あると URI を隠す。片方だけを許す。
    if root.images.iter().any(|i| i.uri.is_some() == i.buffer_view.is_some() || (i.buffer_view.is_some() && i.mime_type.is_none())) {
        return Err(bad("画像の参照先が不正です"));
    }
    let doc = gltf::Document::from_json(root).map_err(|_| bad("GLB の参照かデータ形式が不正です"))?;
    let length = doc.buffers().next().map_or(0, |b| b.length());
    if length > blob.len() || blob.len() - length > 3 {
        return Err(bad("GLB のバッファ長が一致しません"));
    }
    let blob = &blob[..length];
    glb::check_layout(&doc, blob)?;

    let mut clips = Vec::new();
    let mut total = 0;
    for a in doc.animations() {
        let mut seen = HashSet::new();
        for channel in a.channels() {
            // gltf 1.4 の Animation::validate は target の番号と path まで検査しない。
            let target = &doc.as_json().animations[a.index()].channels[channel.index()].target;
            if target.node.value() >= doc.as_json().nodes.len() || matches!(target.path, gltf::json::validation::Checked::Invalid) {
                return Err(bad("アニメーションの対象が不正です"));
            }
            if channel.target().property() != Property::Rotation {
                continue;
            }
            let node = channel.target().node();
            if clips.len() >= 1024 {
                return Err(limit("回転クリップが 1,024 本を超えています"));
            }
            if !seen.insert(node.index()) || doc.as_json().nodes[node.index()].matrix.is_some() {
                return Err(bad("同じノードに回転が重複しているか、行列が指定されています"));
            }
            clips.push(RotationClip {
                animation: a.index(),
                node: node.index(),
                name: label(a.name(), "animation", a.index())?,
                target: label(node.name(), "node", node.index())?,
                keys: rotations(&channel, blob, &mut total)?,
            });
        }
    }
    Ok(clips)
}

fn rotations(channel: &Channel<'_>, blob: &[u8], total: &mut usize) -> Result<Vec<Keyframe>, GeomError> {
    let sampler = channel.sampler();
    if sampler.interpolation() != Interpolation::Linear {
        return Err(GeomError::new("unsupported", "回転の補間は LINEAR のみ対応しています"));
    }
    let (input, output) = (sampler.input(), sampler.output());
    let count = input.count();
    if count == 0 || output.count() != count {
        return Err(bad("時刻と回転が同じ件数で必要です"));
    }
    if count > 10_000 || *total + count > 100_000 {
        return Err(limit("回転キーは 1 本 1 万、合計 10 万までです"));
    }
    *total += count;
    for (a, dim) in [(input, Dimensions::Scalar), (output, Dimensions::Vec4)] {
        let view = a.view().ok_or_else(|| bad("回転のバッファがありません"))?;
        if a.data_type() != DataType::F32 || a.dimensions() != dim || a.normalized() || view.stride().is_some() {
            return Err(GeomError::new("unsupported", "連続配置の FLOAT の時刻と四元数に対応しています"));
        }
        if !a.offset().is_multiple_of(4) || !view.offset().is_multiple_of(4) {
            return Err(bad("時刻か回転の位置が 4 バイト境界にありません"));
        }
    }
    let reader = channel.reader(|_| Some(blob));
    let (Some(times), Some(ReadOutputs::Rotations(values))) = (reader.read_inputs(), reader.read_outputs()) else {
        return Err(bad("時刻か回転を読み取れません"));
    };
    let mut keys: Vec<Keyframe> = Vec::with_capacity(count);
    for (time, value) in times.zip(values.into_f32()) {
        if !(0.0..=86_400.0).contains(&time) || keys.last().is_some_and(|k| time - k.time < 1e-6) {
            return Err(bad("時刻は 0〜86,400 秒で、1 μs 以上の間隔で増加する必要があります"));
        }
        let q = Quat::from_array(value);
        if !q.is_finite() || (q.length_squared() - 1.0).abs() > 1e-4 {
            return Err(bad("回転が単位四元数ではありません"));
        }
        let transform = Transform { rotation: q.normalize().to_array(), ..Default::default() };
        keys.push(Keyframe { time, transform, ease: Ease::Linear });
    }
    if keys.len() != count {
        return Err(bad("回転キーが不足しています"));
    }
    Ok(keys)
}
