//! ジョブの記録と状態遷移 (docs/contracts/CONTRACTS.md §5)。

use crate::store::{Store, lock_file, new_id, sha256, valid_id, write_atomic};
use crate::{KaiError, Result, time};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, File};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    Interrupted,
}

impl JobStatus {
    pub fn is_done(self) -> bool {
        !matches!(self, Self::Queued | Self::Running)
    }
    fn can_become(self, next: Self) -> bool {
        match self {
            Self::Queued => next != Self::Succeeded,
            Self::Running => next != Self::Queued,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    /// generate / render / import / review / aero / world_render / movie
    pub kind: String,
    pub engine: String,
    pub engine_version: Option<String>,
    pub origin: String,
    pub status: JobStatus,
    /// 0〜1。分からない間は None
    pub progress: Option<f32>,
    pub message: String,
    pub params: Value,
    pub payload_sha256: String,
    pub request_id: Option<String>,
    pub retry_of: Option<String>,
    /// 始めたときに使われていたリビジョン (INV-003)
    pub base_revision: Option<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub elapsed_ms: Option<u64>,
    pub error: Option<KaiError>,
    pub result: Option<Value>,
    pub warnings: Vec<String>,
}

fn request_job_id(engine: &str, kind: &str, request_id: &str) -> String {
    // 界が自分で済ませる書き出しと、Blender で撮る書き出しは、同じ依頼の内容違いとして見分ける
    let engine = if ["blender", "kai"].contains(&engine) { String::new() } else { format!("{engine}:") };
    format!("job_{}", &sha256(format!("{engine}{kind}:{request_id}").as_bytes())[..32])
}

/// 実行中のジョブの持ち主。落とすとロックが外れ、ほかから「中断」と分かる。
pub struct Owner {
    pub job: Job,
    store: Store,
    _lock: File,
    started: std::time::Instant,
}

impl Store {
    fn job_dir(&self, id: &str) -> Result<PathBuf> {
        if !valid_id(id, "job") {
            return Err(KaiError::invalid("処理 ID の形式が不正です"));
        }
        self.path(&format!("jobs/{id}"))
    }

    /// ジョブのフォルダの中のファイル。ファイル自体がリンクで外を指していても断る (INV-006)。
    fn job_file(&self, id: &str, name: &str) -> Result<PathBuf> {
        self.job_dir(id)?;
        self.path(&format!("jobs/{id}/{name}"))
    }

    fn write_job(&self, j: &Job) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(j).map_err(|e| KaiError::new("internal", e.to_string()))?;
        write_atomic(&self.job_file(&j.id, "job.json")?, &bytes)
    }

    /// 同じ依頼のジョブがあれば返す。対象のモデルやファイルが後で無くなっていても、再送には前の結果を返せる (INV-004)。
    pub fn replay_job(&self, engine: &str, kind: &str, params: &Value, request_id: Option<&str>) -> Result<Option<Job>> {
        let Some(r) = request_id else { return Ok(None) };
        let id = request_job_id(engine, kind, r);
        if !self.job_file(&id, "job.json")?.is_file() {
            return Ok(None);
        }
        self.same_job(&id, &sha256(params.to_string().as_bytes())).map(Some)
    }

    /// この依頼 ID から作った処理。内容は比べない。
    pub(crate) fn requested_job(&self, engine: &str, kind: &str, request_id: &str) -> Result<Option<Job>> {
        let id = request_job_id(engine, kind, request_id);
        if self.job_file(&id, "job.json")?.is_file() { self.job(&id).map(Some) } else { Ok(None) }
    }

    fn same_job(&self, id: &str, payload_sha256: &str) -> Result<Job> {
        let old = self.job(id)?;
        if old.payload_sha256 != payload_sha256 {
            return Err(KaiError::new(
                "idempotency_mismatch",
                "同じ request_id で内容の違う処理が届きました。新しい request_id を使ってください",
            ));
        }
        Ok(old)
    }

    /// 新しいジョブを作る。同じ request_id なら新しく作らず、前のジョブを返す (INV-004)。
    pub fn create_job(&self, mut job: Job) -> Result<(Job, Option<Owner>)> {
        job.payload_sha256 = sha256(job.params.to_string().as_bytes());
        // request_id から ID を決めるので、同時に届いてもフォルダの作成が 1 度しか成功しない
        job.id = match &job.request_id {
            Some(r) => request_job_id(&job.engine, &job.kind, r),
            None => new_id("job"),
        };
        let dir = self.job_dir(&job.id)?;
        let staging = dir.with_file_name(format!(".staging-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir(&staging)?;
        let made = (|| -> Result<bool> {
            write_atomic(&staging.join("job.json"), &serde_json::to_vec_pretty(&job).expect("json"))?;
            match fs::rename(&staging, &dir) {
                Ok(()) => Ok(true),
                Err(_) if dir.join("job.json").is_file() => Ok(false),
                Err(e) => Err(e.into()),
            }
        })();
        if !matches!(made, Ok(true)) {
            let _ = fs::remove_dir_all(&staging);
        }
        if !made? {
            return Ok((self.same_job(&job.id, &job.payload_sha256)?, None));
        }
        let lock =
            lock_file(&dir.join("owner.lock"), Duration::from_secs(5))?.ok_or_else(|| KaiError::new("busy", "処理を開始できません"))?;
        Ok((job.clone(), Some(Owner { job, store: self.clone(), _lock: lock, started: std::time::Instant::now() })))
    }

    pub fn job(&self, id: &str) -> Result<Job> {
        let (file, lock) = (self.job_file(id, "job.json")?, self.job_file(id, "owner.lock")?);
        let read = || -> Result<Job> {
            let bytes = fs::read(&file).map_err(|_| KaiError::not_found(format!("処理 {id} がありません")))?;
            serde_json::from_slice(&bytes).map_err(|e| KaiError::corrupt(e.to_string()))
        };
        let job = read()?;
        if job.status.is_done() {
            return Ok(job);
        }
        // 作られた直後で、持ち主がまだロックを取っていない間は中断とみなさない
        let fresh =
            fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e < Duration::from_secs(3));
        if !lock.exists() && fresh {
            return Ok(job);
        }
        let Some(_l) = lock_file(&lock, Duration::ZERO)? else { return Ok(job) };
        // 持ち主が終わる直前に書いた結果を消さないよう、ロックを取ってから読み直す
        let mut job = read()?;
        if !job.status.is_done() {
            job.status = JobStatus::Interrupted;
            job.finished_at = Some(time::now());
            job.message = "実行していたプロセスが終了したため中断しました".into();
            job.error = Some(KaiError::new("interrupted", job.message.clone()));
            self.write_job(&job)?;
            if job.kind == "movie" {
                crate::movie::clear_parts(&self.job_dir(id)?);
            }
        }
        Ok(job)
    }

    pub fn jobs(&self) -> Result<Vec<Job>> {
        let mut out = Vec::new();
        for e in fs::read_dir(self.path("jobs")?)? {
            let name = e?.file_name().to_string_lossy().into_owned();
            if valid_id(&name, "job")
                && let Ok(j) = self.job(&name)
            {
                out.push(j);
            }
        }
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        Ok(out)
    }

    /// 中止を頼む。止めるのは持ち主自身で、ほかのプロセスには触らない。
    pub fn request_cancel(&self, id: &str) -> Result<Job> {
        let job = self.job(id)?;
        if !job.status.is_done() {
            fs::write(self.job_file(id, "cancel")?, b"")?;
        }
        Ok(job)
    }

    /// 止まったのは、人が中止を頼んだからか。界を閉じたときと見分ける。
    pub fn cancel_requested(&self, id: &str) -> bool {
        self.job_file(id, "cancel").is_ok_and(|f| f.exists())
    }

    pub fn job_log(&self, id: &str, max: usize) -> Result<String> {
        let bytes = fs::read(self.job_file(id, "log.txt")?).unwrap_or_default();
        Ok(String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(max)..]).into_owned())
    }
}

impl Owner {
    pub fn dir(&self) -> Result<PathBuf> {
        self.store.job_dir(&self.job.id)
    }

    pub fn cancelled(&self) -> bool {
        self.dir().is_ok_and(|d| d.join("cancel").exists())
    }

    pub fn progress(&mut self, p: Option<f32>, message: &str) {
        self.job.progress = p.map(|v| v.clamp(0.0, 1.0));
        self.job.message = message.chars().take(200).collect();
        let _ = self.store.write_job(&self.job);
    }

    pub fn set(&mut self, next: JobStatus) -> Result<()> {
        if !self.job.status.can_become(next) {
            return Err(KaiError::new("invalid_transition", format!("{:?} から {:?} へは変わりません", self.job.status, next)));
        }
        let before = self.job.clone();
        self.job.status = next;
        if next == JobStatus::Running {
            self.job.started_at = Some(time::now());
        }
        if next.is_done() {
            self.job.finished_at = Some(time::now());
            self.job.elapsed_ms = Some(self.started.elapsed().as_millis() as u64);
        }
        self.store.write_job(&self.job).inspect_err(|_| self.job = before)
    }

    pub fn finish(&mut self, r: Result<Value>) {
        let next = match r {
            Ok(v) => {
                self.job.result = Some(v);
                self.job.progress = Some(1.0);
                self.job.message = "完了".into();
                JobStatus::Succeeded
            }
            Err(e) => {
                self.job.message = e.message.clone();
                let s = if e.code == "cancelled" { JobStatus::Cancelled } else { JobStatus::Failed };
                self.job.error = Some(e);
                s
            }
        };
        let _ = self.set(next);
    }
}
