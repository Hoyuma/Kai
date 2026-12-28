//! プロジェクトフォルダの読み書き。不変の版と、差し替える 1 つのポインタ (ADR 0003)。

use crate::model::*;
use crate::{KaiError, Result, paths, time};
use kai_geom::{Model, Part, glb};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_APPLIED: usize = 512;
const DIRS: [&str; 8] = ["states", "revisions", "imports", "derived", "exports", "work", "jobs", "reviews"];

/// 障害注入の口。テストが処理の途中で失敗させるために使う。
pub type FaultHook = Arc<dyn Fn(&str) -> std::io::Result<()> + Send + Sync>;

#[derive(Clone)]
pub struct Store {
    root: PathBuf,
    fault: Option<FaultHook>,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub project: ProjectFile,
    pub state: SceneState,
    pub warnings: Vec<String>,
}

/// 編集の付帯情報。
#[derive(Debug, Clone, Default)]
pub struct Edit {
    pub label: String,
    pub origin: String,
    pub request_id: Option<String>,
    /// 依頼の内容のハッシュ (同じ request_id で違う内容を見つける)
    pub payload: String,
    pub base_generation: Option<u64>,
}

pub struct RevisionDraft {
    pub asset_id: String,
    pub parent: Option<String>,
    pub note: String,
    pub provenance: Provenance,
    pub recipe: Option<Recipe>,
    /// (役割, 保存名, 中身の元)
    pub files: Vec<(FileRole, String, PathBuf)>,
    pub measurement: kai_geom::Measurement,
    pub solid: Option<SolidMeasurement>,
    pub checks: Vec<kai_geom::Check>,
    pub warnings: Vec<String>,
}

pub fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn sha256_file(path: &Path) -> Result<(String, u64)> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut n = 0u64;
    loop {
        let k = std::io::Read::read(&mut f, &mut buf)?;
        if k == 0 {
            break;
        }
        h.update(&buf[..k]);
        n += k as u64;
    }
    Ok((hex(&h.finalize()), n))
}

pub fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", uuid::Uuid::new_v4().simple())
}

pub fn valid_id(id: &str, prefix: &str) -> bool {
    id.strip_prefix(prefix).and_then(|r| r.strip_prefix('_')).is_some_and(|r| r.len() == 32 && r.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// 同じフォルダの一時ファイルに書き、ディスクへ届けてから差し替える。
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_file_name(format!(".{}.tmp", uuid::Uuid::new_v4().simple()));
    let done = (|| -> std::io::Result<()> {
        let mut f = File::create_new(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        // ウイルス対策などが一瞬つかんでいる場合だけ、短くやり直す
        let mut tries = 0;
        loop {
            match fs::rename(&tmp, path) {
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && tries < 20 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(25));
                }
                r => return r,
            }
        }
    })();
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(done?)
}

fn to_json<T: Serialize>(v: &T) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(v).map_err(|e| KaiError::new("internal", e.to_string()))
}

fn parse<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|e| KaiError::corrupt(format!("{what} を読めません: {e}")))
}

/// 書き込みの権利。1 つのプロジェクトに同時に 1 つだけ。
pub struct Tx<'a> {
    store: &'a Store,
    _lock: File,
    pub snap: Snapshot,
}

impl Store {
    pub fn create(workspace: &Path, name: &str) -> Result<Store> {
        paths::check_name(name)?;
        fs::create_dir_all(workspace)?;
        let root = paths::resolve(workspace, name)?;
        // 既にあるフォルダには決して書かない (INV-001)
        fs::create_dir(&root).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => KaiError::new("already_exists", format!("「{name}」という名前は既に使われています")),
            _ => e.into(),
        })?;
        for d in DIRS {
            fs::create_dir(root.join(d))?;
        }
        let store = Store { root, fault: None };
        let state = SceneState {
            seq: 0,
            parent: None,
            created_at: time::now(),
            origin: "kai".into(),
            label: "プロジェクトを作成".into(),
            assets: vec![],
            nodes: vec![],
        };
        let head = store.write_state(&state)?;
        store.write_project(&ProjectFile {
            format: FORMAT.into(),
            format_version: FORMAT_VERSION,
            id: new_id("prj"),
            name: name.into(),
            created_at: time::now(),
            units: "meter".into(),
            axes: "right_handed_y_up".into(),
            generation: 1,
            head,
            redo: vec![],
            applied: vec![],
        })?;
        Ok(store)
    }

    pub fn open(root: &Path) -> Result<Store> {
        if !root.join("project.json").is_file() && !root.join("project.json.bak").is_file() {
            return Err(KaiError::not_found("界のプロジェクトではありません (project.json がありません)"));
        }
        let store = Store { root: root.to_path_buf(), fault: None };
        // 内部のフォルダがリンクだと、中を読むつもりで外へ出てしまう。読む前に断る (INV-006)
        for d in DIRS {
            store.path(d)?;
        }
        store.load()?;
        for d in DIRS {
            fs::create_dir_all(store.path(d)?)?;
        }
        Ok(store)
    }

    pub fn with_fault(mut self, hook: FaultHook) -> Store {
        self.fault = Some(hook);
        self
    }

    fn fault(&self, point: &str) -> Result<()> {
        match &self.fault {
            Some(f) => Ok(f(point)?),
            None => Ok(()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path(&self, rel: &str) -> Result<PathBuf> {
        paths::resolve(&self.root, rel)
    }

    pub fn generation(&self) -> Result<u64> {
        Ok(self.read_project()?.0.generation)
    }

    fn read_project(&self) -> Result<(ProjectFile, Vec<String>)> {
        let read = |name: &str| -> Result<ProjectFile> {
            let v: Value = parse(&fs::read(self.path(name)?)?, name)?;
            if v["format"] != FORMAT {
                return Err(KaiError::corrupt("界のプロジェクトの形式ではありません"));
            }
            // 新しい版で作られたものは、欠けた情報に気づけないので触らない
            if v["format_version"].as_u64().is_none_or(|n| n > u64::from(FORMAT_VERSION)) {
                return Err(KaiError::new("unsupported", "新しい版の界で作られたプロジェクトです。界を更新してください"));
            }
            serde_json::from_value(v).map_err(|e| KaiError::corrupt(e.to_string()))
        };
        match read("project.json") {
            Ok(p) => Ok((p, vec![])),
            Err(e) if e.code == "unsupported" => Err(e),
            Err(first) => match read("project.json.bak") {
                Ok(p) => Ok((p, vec!["project.json が読めないため、1 つ前の保存から開きました".into()])),
                Err(_) => Err(first),
            },
        }
    }

    fn read_state(&self, head: &HeadRef) -> Result<SceneState> {
        let bytes = fs::read(self.path(&format!("states/{:06}.json", head.seq))?)
            .map_err(|e| KaiError::corrupt(format!("シーンの版 {} がありません: {e}", head.seq)))?;
        if sha256(&bytes) != head.sha256 {
            return Err(KaiError::corrupt(format!("シーンの版 {} の内容が記録と一致しません", head.seq)));
        }
        parse(&bytes, "シーン")
    }

    pub fn load(&self) -> Result<Snapshot> {
        let (project, mut warnings) = self.read_project()?;
        match self.read_state(&project.head) {
            Ok(state) => Ok(Snapshot { project, state, warnings }),
            Err(e) => {
                // 今の版が壊れていても、1 つ前の保存が無事ならそちらで開く
                let bak: ProjectFile =
                    fs::read(self.path("project.json.bak")?).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(|| e.clone())?;
                let state = self.read_state(&bak.head).map_err(|_| e.clone())?;
                warnings.push(format!("{}。1 つ前の版で開きました", e.message));
                // 適用済みの依頼や、やり直しの列も、戻した版のものに揃える。失われた変更を「適用済み」と答えないため。
                // 世代だけは進んだ値を保ち、古い編集を見分けられるようにする
                Ok(Snapshot { project: ProjectFile { generation: project.generation, ..bak }, state, warnings })
            }
        }
    }

    fn write_state(&self, s: &SceneState) -> Result<HeadRef> {
        let bytes = to_json(s)?;
        write_atomic(&self.path(&format!("states/{:06}.json", s.seq))?, &bytes)?;
        Ok(HeadRef { seq: s.seq, sha256: sha256(&bytes) })
    }

    fn write_project(&self, p: &ProjectFile) -> Result<()> {
        write_atomic(&self.path("project.json")?, &to_json(p)?)
    }

    pub fn begin(&self) -> Result<Tx<'_>> {
        let lock = lock_file(&self.path(".lock")?, Duration::from_secs(10))?
            .ok_or_else(|| KaiError::new("busy", "ほかの界がこのプロジェクトに書き込み中です。少し待ってやり直してください"))?;
        Ok(Tx { store: self, _lock: lock, snap: self.load()? })
    }

    // ---- リビジョン ----

    pub fn revision(&self, id: &str) -> Result<Revision> {
        if !valid_id(id, "rev") {
            return Err(KaiError::invalid("リビジョン ID の形式が不正です"));
        }
        let p = self.path(&format!("revisions/{id}/revision.json"))?;
        let bytes = fs::read(&p).map_err(|_| KaiError::not_found(format!("リビジョン {id} がありません")))?;
        parse(&bytes, "リビジョン")
    }

    /// あるモデルの全リビジョン。Undo した版も消えずに残る。
    pub fn revisions(&self, asset_id: &str) -> Result<Vec<Revision>> {
        let mut out: Vec<Revision> = Vec::new();
        for e in fs::read_dir(self.path("revisions")?)? {
            let name = e?.file_name().to_string_lossy().into_owned();
            if let Ok(r) = self.revision(&name)
                && r.asset_id == asset_id
            {
                out.push(r);
            }
        }
        out.sort_by_key(|r| r.number);
        Ok(out)
    }

    /// 記録したハッシュと照合したうえで、原本や表示用ファイルの場所を返す。
    pub fn revision_file(&self, rev: &Revision, role: FileRole) -> Result<PathBuf> {
        let f = rev.file(role).ok_or_else(|| KaiError::not_found("このリビジョンに該当するファイルはありません"))?;
        let path = self.path(&format!("revisions/{}/{}", rev.id, f.name))?;
        let (sha, _) = sha256_file(&path).map_err(|e| KaiError::corrupt(format!("{} を読めません: {}", f.name, e.message)))?;
        if sha != f.sha256 {
            return Err(KaiError::corrupt(format!("{} が保存後に書き換えられています。使用を止めました", f.name)));
        }
        Ok(path)
    }

    /// 表示用の形状。界の基本形状は生成パラメーターから毎回作り直す。
    pub fn load_model(&self, rev: &Revision) -> Result<Model> {
        if let Some(r) = &rev.recipe {
            return build_recipe(r);
        }
        Ok(glb::read(&fs::read(self.revision_file(rev, FileRole::Display)?)?)?)
    }
}

pub fn build_recipe(r: &Recipe) -> Result<Model> {
    r.material.check()?;
    Ok(Model {
        parts: vec![Part {
            name: r.primitive.label().into(),
            parent: None,
            object: None,
            mesh: r.primitive.build()?,
            material: r.material.clone(),
        }],
        warnings: vec![],
    })
}

/// 時間内に取れなければ None。プロセスが落ちれば OS が解放する。
pub fn lock_file(path: &Path, wait: Duration) -> Result<Option<File>> {
    let f = File::options().create(true).truncate(false).write(true).read(true).open(path)?;
    let start = Instant::now();
    loop {
        match f.try_lock() {
            Ok(()) => return Ok(Some(f)),
            Err(fs::TryLockError::WouldBlock) if start.elapsed() < wait => std::thread::sleep(Duration::from_millis(15)),
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(e)) => return Err(e.into()),
        }
    }
}

impl Tx<'_> {
    /// 同じ依頼が適用済みなら、そのときの結果を返す。
    pub fn replay<T: DeserializeOwned>(&self, edit: &Edit) -> Result<Option<T>> {
        let Some(id) = &edit.request_id else { return Ok(None) };
        let Some(a) = self.snap.project.applied.iter().find(|a| &a.request_id == id) else { return Ok(None) };
        if a.payload_sha256 != sha256(edit.payload.as_bytes()) {
            return Err(KaiError::new(
                "idempotency_mismatch",
                "同じ request_id で内容の違う依頼が届きました。新しい request_id を使ってください",
            ));
        }
        serde_json::from_value(a.result.clone()).map(Some).map_err(|e| KaiError::corrupt(e.to_string()))
    }

    pub fn check_base(&self, base: Option<u64>) -> Result<()> {
        match base {
            Some(b) if b != self.snap.project.generation => Err(KaiError::conflict(format!(
                "ほかの編集が先に入りました (見ていた世代 {b}、今の世代 {})。読み直してからやり直してください",
                self.snap.project.generation
            ))),
            _ => Ok(()),
        }
    }

    /// 作業フォルダで組み立ててから、名前の変更 1 回で公開する。
    pub fn publish_revision(&mut self, d: RevisionDraft) -> Result<Revision> {
        let number = self.store.revisions(&d.asset_id)?.last().map_or(0, |r| r.number) + 1;
        let id = new_id("rev");
        let staging = self.store.path(&format!("revisions/.staging-{id}"))?;
        fs::create_dir(&staging)?;
        let built = (|| -> Result<Revision> {
            let mut files = Vec::new();
            for (role, name, from) in &d.files {
                paths::check_name(name)?;
                let to = staging.join(name);
                fs::copy(from, &to)?;
                File::options().write(true).open(&to)?.sync_all()?;
                let (sha256, bytes) = sha256_file(&to)?;
                files.push(RevisionFile { role: *role, name: name.clone(), sha256, bytes });
                self.store.fault("revision.file")?;
            }
            let rev = Revision {
                id: id.clone(),
                asset_id: d.asset_id.clone(),
                number,
                parent: d.parent.clone(),
                created_at: time::now(),
                note: d.note.clone(),
                provenance: d.provenance.clone(),
                recipe: d.recipe.clone(),
                files,
                status: kai_geom::overall(&d.checks),
                measurement: d.measurement.clone(),
                solid: d.solid.clone(),
                checks: d.checks.clone(),
                warnings: d.warnings.clone(),
            };
            write_atomic(&staging.join("revision.json"), &to_json(&rev)?)?;
            self.store.fault("revision.publish")?;
            fs::rename(&staging, self.store.path(&format!("revisions/{id}"))?)?;
            Ok(rev)
        })();
        if built.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        built
    }

    /// 新しい版を書き、最後に `project.json` を差し替える。
    pub fn commit<T: Serialize>(self, edit: &Edit, assets: Vec<Asset>, nodes: Vec<Node>, result: &T) -> Result<Snapshot> {
        let p = &self.snap.project;
        // 途中で落ちた版の番号とも重ならないようにする
        let mut seq = p.head.seq.max(p.redo.iter().map(|r| r.seq).max().unwrap_or(0)) + 1;
        while self.store.path(&format!("states/{seq:06}.json"))?.exists() {
            seq += 1;
        }
        let state = SceneState {
            seq,
            parent: Some(p.head.clone()),
            created_at: time::now(),
            origin: edit.origin.clone(),
            label: edit.label.clone(),
            assets,
            nodes,
        };
        let head = self.store.write_state(&state)?;
        self.store.fault("commit.state")?;
        let mut next = ProjectFile { head, redo: vec![], ..p.clone() };
        if let Some(id) = &edit.request_id {
            next.applied.push(Applied {
                request_id: id.clone(),
                payload_sha256: sha256(edit.payload.as_bytes()),
                result: serde_json::to_value(result).map_err(|e| KaiError::new("internal", e.to_string()))?,
            });
            let extra = next.applied.len().saturating_sub(MAX_APPLIED);
            next.applied.drain(..extra);
        }
        self.finish(next, state)
    }

    fn finish(self, mut next: ProjectFile, state: SceneState) -> Result<Snapshot> {
        next.generation += 1;
        if self.snap.warnings.is_empty() {
            write_atomic(&self.store.path("project.json.bak")?, &to_json(&self.snap.project)?)?;
        }
        self.store.fault("commit.head")?;
        self.store.write_project(&next)?;
        Ok(Snapshot { project: next, state, warnings: vec![] })
    }

    pub fn undo(self) -> Result<Snapshot> {
        let parent = self.snap.state.parent.clone().ok_or_else(|| KaiError::new("nothing_to_undo", "これより前の状態はありません"))?;
        let state = self.store.read_state(&parent)?;
        let mut next = self.snap.project.clone();
        next.redo.push(std::mem::replace(&mut next.head, parent));
        self.finish(next, state)
    }

    pub fn redo(self) -> Result<Snapshot> {
        let mut next = self.snap.project.clone();
        let head = next.redo.pop().ok_or_else(|| KaiError::new("nothing_to_redo", "やり直す操作はありません"))?;
        let state = self.store.read_state(&head)?;
        next.head = head;
        self.finish(next, state)
    }
}
