//! 時刻指定の静止交換。形と粒は描画済みのフレームからだけ読む。
use super::{Frame, KaiError, Result, WorldState, expected};
use kai_geom::Model;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(super) struct Probe {
    before_cm: [f32; 3],
    pub after_cm: [f32; 3],
}

impl Probe {
    pub fn error_cm(&self, actual: [f32; 3]) -> Option<f32> {
        let at = glam::Vec3::from(self.after_cm);
        let error = at.distance(actual.into());
        (error <= 0.01 && error < 0.5 * at.distance(self.before_cm.into())).then_some(error)
    }
}

#[derive(Deserialize)]
pub(super) struct Sample {
    pub grains: usize,
    pub probe: Option<Probe>,
}

/// 頂点の順番は界の変形処理内でだけ共有する。UEでの分割・並べ替えを許す。
pub(super) fn probe(original: Option<&Model>, frame: &Frame) -> Result<Probe> {
    let missing = || KaiError::new("incomplete", "変形地形の頂点を照合できません");
    let before = original.ok_or_else(missing)?;
    let after = &frame.batches.iter().find(|b| b.key.starts_with("marked:")).ok_or_else(missing)?.model;
    let mut deepest = None;
    let mut depth = 0.;
    if before.parts.len() != after.parts.len() {
        return Err(missing());
    }
    for (a, b) in before.parts.iter().zip(&after.parts) {
        if a.mesh.positions.len() != b.mesh.positions.len() {
            return Err(missing());
        }
        for (&p, &q) in a.mesh.positions.iter().zip(&b.mesh.positions) {
            if p[1] - q[1] > depth {
                depth = p[1] - q[1];
                deepest = Some(Probe { before_cm: expected(p), after_cm: expected(q) });
            }
        }
    }
    deepest.ok_or_else(missing)
}

pub(super) fn validate_sources(s: &WorldState) -> Result<()> {
    s.check_conditions()?;
    if s.impacts.iter().any(|b| !s.nodes.iter().any(|n| n.id == b.input.node_id && n.revision.as_ref() == Some(&b.revision_id))) {
        return Err(KaiError::new("unsupported", "接触時の配置と固定版を表示してから書き出してください"));
    }
    Ok(())
}
