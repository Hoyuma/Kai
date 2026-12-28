//! 決定版: 人が選んだ「このモデルの、いまの答え」(ADR 0017、CONTRACTS §13)。
//! 形の編集ではないので、シーンの版にも Undo にも入れず、1 回の決定を 1 つのファイルに足していく。

use crate::service::find_asset;
use crate::store::{Store, valid_id, write_atomic};
use crate::{Kai, KaiError, Result, time};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Final {
    pub format: String,
    pub version: u32,
    pub seq: u64,
    pub asset_id: String,
    /// None は、決定版を外した記録
    pub revision_id: Option<String>,
    pub at: String,
}

impl Store {
    /// 最後の決定。外した後は `revision_id` が None の記録が返り、一度も決めていなければ None。
    /// 読めないときに 1 つ前で代用すると、人の決定を黙って変えてしまうので、断る。
    pub fn last_final(&self, asset_id: &str) -> Result<Option<Final>> {
        if !valid_id(asset_id, "ast") {
            return Err(KaiError::invalid("モデルの ID の形式が不正です"));
        }
        let last = self.final_seq(asset_id)?;
        if last == 0 {
            return Ok(None);
        }
        let broken = || KaiError::corrupt("決定版の記録が壊れています。PC の画面で決め直してください");
        let bytes = std::fs::read(self.path(&format!("finals/{asset_id}/{last:06}.json"))?).map_err(|_| broken())?;
        let f: Final = serde_json::from_slice(&bytes).map_err(|_| broken())?;
        let ok = f.format == "kai.final" && f.version == 1 && f.seq == last && f.asset_id == asset_id;
        if ok { Ok(Some(f)) } else { Err(broken()) }
    }

    /// 最後の番号。記録が壊れていても、決め直せるようにする。
    pub fn final_seq(&self, asset_id: &str) -> Result<u64> {
        let dir = self.path(&format!("finals/{asset_id}"))?;
        if !dir.exists() {
            return Ok(0);
        }
        let mut last = 0u64;
        for e in std::fs::read_dir(dir)? {
            let name = e?.file_name().to_string_lossy().into_owned();
            last = last.max(name.strip_suffix(".json").and_then(|n| n.parse().ok()).unwrap_or(0));
        }
        Ok(last)
    }
}

impl Kai {
    /// 決定版を決める。`revision` が None なら外す。画面の前の人だけができる (INV-015)。
    /// `seen` は、画面が見ていた最後の番号。一度も決めていなければ 0。
    pub fn set_final(&self, store: &Store, asset_id: &str, revision: Option<&str>, seen: u64) -> Result<Final> {
        self.only_ui()?;
        // 書き込みの権利を持っている間に、確かめて書く
        let tx = store.begin()?;
        find_asset(&tx.snap.state, asset_id)?;
        if !valid_id(asset_id, "ast") {
            return Err(KaiError::corrupt("モデルの ID の形式が不正です"));
        }
        if let Some(id) = revision
            && store.revision(id)?.asset_id != asset_id
        {
            return Err(KaiError::invalid("この版は、ほかのモデルのものです"));
        }
        let last = store.final_seq(asset_id)?;
        if last != seen {
            return Err(KaiError::conflict("ほかの画面で、決定版が変えられています。読み直してからやり直してください"));
        }
        let f = Final {
            format: "kai.final".into(),
            version: 1,
            seq: last + 1,
            asset_id: asset_id.into(),
            revision_id: revision.map(Into::into),
            at: time::now(),
        };
        std::fs::create_dir_all(store.path(&format!("finals/{asset_id}"))?)?;
        let bytes = serde_json::to_vec_pretty(&f).map_err(|e| KaiError::new("internal", e.to_string()))?;
        write_atomic(&store.path(&format!("finals/{asset_id}/{:06}.json", f.seq))?, &bytes)?;
        Ok(f)
    }

    /// モデルごとの決定版。壊れた記録は、理由を付けて返す。
    pub fn finals(&self, store: &Store) -> Result<Vec<Value>> {
        let snap = store.load()?;
        Ok(snap
            .state
            .assets
            .iter()
            .filter_map(|a| match store.last_final(&a.id) {
                Ok(f) => f.and_then(|f| Some(json!({"asset_id": a.id, "revision_id": f.revision_id?, "decided_at": f.at}))),
                Err(e) => Some(json!({"asset_id": a.id, "error": e})),
            })
            .collect())
    }
}
