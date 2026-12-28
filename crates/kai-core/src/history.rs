//! 読み取り専用の操作履歴 (ADR 0031)。
use crate::model::{HeadRef, SceneState};
use crate::world::WorldState;
use crate::{Kai, KaiError, Result, Store};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Entry {
    pub seq: u64,
    pub created_at: String,
    pub origin: String,
    pub label: String,
    #[serde(skip)]
    parent: Option<HeadRef>,
}

impl From<SceneState> for Entry {
    fn from(s: SceneState) -> Self {
        Self { seq: s.seq, created_at: s.created_at, origin: s.origin, label: s.label, parent: s.parent }
    }
}

impl From<WorldState> for Entry {
    fn from(s: WorldState) -> Self {
        Self { seq: s.seq, created_at: s.created_at, origin: s.origin, label: s.label, parent: s.parent }
    }
}

#[derive(Debug, Serialize)]
pub struct History {
    pub world_id: Option<String>,
    pub generation: u64,
    pub current: Entry,
    pub past: Vec<Entry>,
    pub redo: Vec<Entry>,
    pub more_past: bool,
    pub more_redo: bool,
    pub warnings: Vec<String>,
}

impl Kai {
    /// 造形か、指定した 1 つの世界の操作履歴。現在の前後を、近い順に最大 32 件まで。
    pub fn edit_history(&self, store: &Store, world_id: Option<&str>) -> Result<History> {
        // 世代・現在の版・やり直しの列を、同じ保存から取る。以後は不変の版だけをたどる。
        let snap = store.load()?;
        let mut warnings = snap.warnings;
        let (generation, head, future, current) = if let Some(id) = world_id {
            let (w, state, warn) = store.load_world(&snap.project, id)?;
            warnings.extend(warn);
            (w.generation, w.head, w.redo, Entry::from(state))
        } else {
            (snap.project.generation, snap.project.head, snap.project.redo, Entry::from(snap.state))
        };
        let read = |h: &HeadRef| -> Result<Entry> {
            let step = match world_id {
                Some(id) => Entry::from(store.world_version(id, h)?),
                None => Entry::from(store.read_state(h)?),
            };
            if step.seq != h.seq {
                return Err(KaiError::corrupt("履歴の版番号が一致しません"));
            }
            Ok(step)
        };
        if head.seq != current.seq {
            return Err(KaiError::corrupt("現在の版番号が一致しません"));
        }
        let mut past = Vec::new();
        let mut parent = current.parent.clone();
        while let Some(h) = parent.as_ref().filter(|_| past.len() < 15) {
            let step = read(h)?;
            parent = step.parent.clone();
            past.push(step);
        }
        let mut redo = Vec::new();
        let mut previous = &head;
        for h in future.iter().rev().take(16) {
            let step = read(h)?;
            if step.parent.as_ref() != Some(previous) {
                return Err(KaiError::corrupt("やり直す版が履歴につながりません"));
            }
            redo.push(step);
            previous = h;
        }
        Ok(History {
            world_id: world_id.map(str::to_owned),
            generation,
            current,
            more_past: parent.is_some(),
            more_redo: future.len() > redo.len(),
            past,
            redo,
            warnings,
        })
    }
}
