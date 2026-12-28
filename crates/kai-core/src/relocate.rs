//! 作品の置き場と、前の置き場からの引き継ぎ (ADR 0018、CONTRACTS §14)。

use crate::model::HeadRef;
use crate::store::{Store, lock_file, sha256_file, valid_id, write_atomic};
use crate::{Kai, KaiError, Result, paths, process, time};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 引き継いだときの、全ファイルの記録を置く場所
const RECORDS: &str = ".migration";
/// 確かめ終わるまで複製を置く場所
const STAGING: &str = ".incoming";

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default()
}

/// インストーラーが作る、作品の置き場。
pub fn standard_workspace() -> PathBuf {
    let local = std::env::var_os("LOCALAPPDATA").map_or_else(|| home().join("AppData").join("Local"), PathBuf::from);
    local.join("Kai").join("Works")
}

/// インストーラーができる前の置き場。
pub fn previous_workspace() -> PathBuf {
    home().join("KaiProjects")
}

pub fn default_workspace() -> PathBuf {
    std::env::var_os("KAI_WORKSPACE").map_or_else(standard_workspace, PathBuf::from)
}

pub fn is_standard(p: &Path) -> bool {
    p.to_string_lossy().to_lowercase() == standard_workspace().to_string_lossy().to_lowercase()
}

/// 画面に出す場所。利用者の名前を含む所は、変数の名前に置き換える。
pub fn short(p: &Path) -> String {
    let text = p.to_string_lossy().into_owned();
    for var in ["LOCALAPPDATA", "USERPROFILE"] {
        let Some(root) = std::env::var(var).ok().filter(|r| !r.is_empty()) else { continue };
        if let Ok(rest) = p.strip_prefix(&root) {
            return format!("%{var}%\\{}", rest.display());
        }
    }
    text
}

/// AI アプリの中だけに見える写しか。外の界からは、そこに書いた作品が見えない。
fn is_private_copy(real: &Path) -> bool {
    let p = real.to_string_lossy().to_lowercase().replace('/', "\\");
    p.contains("\\appdata\\local\\packages\\") && p.contains("\\localcache\\")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMark {
    pub sha256: String,
    pub bytes: u64,
}
type Files = BTreeMap<String, FileMark>;

/// 作品として読めた中身。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contents {
    pub id: String,
    pub format_version: u32,
    pub generation: u64,
    /// Undo と Redo でたどれるシーンの版
    pub scenes: usize,
    pub revisions: usize,
    pub worlds: usize,
    pub reviews: usize,
    /// 決定版のあるモデル
    pub finals: usize,
}

#[derive(Serialize, Deserialize)]
struct Record {
    format: String,
    version: u32,
    at: String,
    from: String,
    project: String,
    contents: Contents,
    files: Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// まだ引き継いでいない
    Waiting,
    Copied,
    /// 引き継ぎ済みで、元はそのときのまま
    Unchanged,
    /// 引き継いだ後に、元が変わっている
    Changed,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
pub struct Carried {
    pub project: String,
    pub outcome: Outcome,
    pub files: usize,
    pub bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contents: Option<Contents>,
    /// 引き継いだ後に変わったファイル
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<KaiError>,
}

/// 途中の知らせ。`project` は始めた作品、`file` は写したファイル、`copied` は写し終えた複製の場所を渡す。
/// テストは、ここで失敗させたり中身を変えたりする。
pub type Step<'a> = &'a dyn Fn(&str, &Path) -> std::io::Result<()>;

impl Kai {
    /// 既定の置き場が使えない理由。使えるなら None。
    pub fn workspace_problem(&self) -> Option<KaiError> {
        let missing = |m: &str| Some(KaiError::new("workspace_missing", m));
        if !is_standard(&self.workspace) {
            return None;
        }
        match self.workspace.canonicalize() {
            Err(_) => missing(
                "作品の置き場がまだありません。界のインストーラーを実行してください。場所を変えて使うなら --workspace か KAI_WORKSPACE で指定します",
            ),
            Ok(p) if is_private_copy(&p) => {
                missing("作品の置き場が、AI アプリの中だけに見える写しになっています。AI アプリの外で界のインストーラーを実行してください")
            }
            Ok(_) => None,
        }
    }

    /// 置き場を使えるようにする。既定の置き場は自分では作らない (INV-016)。
    pub fn ready_workspace(&self) -> Result<()> {
        match self.workspace_problem() {
            Some(e) => Err(e),
            None => Ok(fs::create_dir_all(&self.workspace)?),
        }
    }

    pub fn show_workspace(&self) -> Result<()> {
        self.ready_workspace()?;
        let windows = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
        process::open_gui(&windows.join("explorer.exe"), &[self.workspace.to_string_lossy().into_owned()], &self.workspace)
    }

    /// 既定の置き場を使っていて、前の置き場に作品が残っていれば、その場所。
    pub fn takeover_source(&self) -> Option<PathBuf> {
        let from = previous_workspace();
        (is_standard(&self.workspace) && self.workspace_problem().is_none() && !projects(&from).ok()?.is_empty()).then_some(from)
    }

    /// 前の置き場の作品を複製し、確かめてから公開する。元は変えない。`copy` が false なら、確かめるだけ。
    pub fn take_over(&self, from: &Path, copy: bool, step: Step) -> Result<Vec<Carried>> {
        self.ready_workspace()?;
        let from = std::path::absolute(from)?;
        let real = from.canonicalize().map_err(|_| KaiError::not_found(format!("{} がありません", from.display())))?;
        let here = self.workspace.canonicalize()?;
        if real.starts_with(&here) || here.starts_with(&real) {
            return Err(KaiError::invalid("引き継ぎ元と今の置き場が重なっています"));
        }
        fs::create_dir_all(paths::resolve(&self.workspace, RECORDS)?)?;
        let _one = lock_file(&paths::resolve(&self.workspace, &format!("{RECORDS}/.lock"))?, Duration::ZERO)?
            .ok_or_else(|| KaiError::new("busy", "ほかの界が引き継ぎの途中です"))?;
        // 前に途中で落ちた複製。まだ公開していないので、消しても作品は失われない
        let staging = paths::resolve(&self.workspace, STAGING)?;
        if staging.exists() {
            fs::remove_dir_all(&staging)?;
        }
        let mut out = Vec::new();
        for name in projects(&from)? {
            let r = step("project", &from.join(&name)).map_err(KaiError::from).and_then(|()| self.carry(&from, &name, copy, step));
            out.push(r.unwrap_or_else(|e| Carried {
                project: name,
                outcome: Outcome::Failed,
                files: 0,
                bytes: 0,
                contents: None,
                changes: vec![],
                error: Some(e),
            }));
        }
        // 中身は作品ごとに片付けてある
        let _ = fs::remove_dir(&staging);
        Ok(out)
    }

    fn carry(&self, from: &Path, name: &str, copy: bool, step: Step) -> Result<Carried> {
        paths::check_name(name)?;
        let source = paths::resolve(from, name)?;
        let target = paths::resolve(&self.workspace, name)?;
        let id = project_id(&source)?;
        let record = paths::resolve(&self.workspace, &format!("{RECORDS}/{id}.json"))?;
        let said = |outcome, files: &Files, contents, changes| Carried {
            project: name.into(),
            outcome,
            files: files.len(),
            bytes: files.values().map(|f| f.bytes).sum(),
            contents,
            changes,
            error: None,
        };

        let same_id = projects(&self.workspace)?.iter().any(|p| project_id(&self.workspace.join(p)).is_ok_and(|x| x == id));
        if target.exists() || same_id {
            let old = fs::read(&record).ok().and_then(|b| serde_json::from_slice::<Record>(&b).ok());
            let Some(old) = old.filter(|r| same_id && r.contents.id == id) else {
                return Err(KaiError::new("already_exists", format!("「{name}」と同じ名前か ID の作品が、もうあります。上書きはしません")));
            };
            let changes = differences(&old.files, &survey(&source)?.files);
            let outcome = if changes.is_empty() { Outcome::Unchanged } else { Outcome::Changed };
            return Ok(said(outcome, &old.files, Some(old.contents), changes));
        }

        let _lock = lock_file(&paths::resolve(&source, ".lock")?, Duration::from_secs(10))?
            .ok_or_else(|| KaiError::new("busy", format!("「{name}」に、ほかの界が書き込み中です。閉じてからやり直してください")))?;
        if has_running_job(&source)? {
            return Err(KaiError::new("busy", format!("「{name}」で動いているジョブがあります。終わってからやり直してください")));
        }
        let before = survey(&source)?;
        if !copy {
            return Ok(said(Outcome::Waiting, &before.files, None, vec![]));
        }

        let staging = paths::resolve(&self.workspace, &format!("{STAGING}/{id}"))?;
        let made = (|| -> Result<Contents> {
            fs::create_dir_all(&staging)?;
            for d in &before.dirs {
                fs::create_dir_all(paths::resolve(&staging, d)?)?;
            }
            for f in before.files.keys() {
                let to = paths::resolve(&staging, f)?;
                let mut w = File::create_new(&to)?;
                std::io::copy(&mut File::open(paths::resolve(&source, f)?)?, &mut w)?;
                w.sync_all()?;
                step("file", &to)?;
            }
            step("copied", &staging)?;
            // 写している間に元が変わっていないことも確かめる
            for (what, now) in [("複製", survey(&staging)?), ("元", survey(&source)?)] {
                if let Some(d) = differences(&before.files, &now.files).first() {
                    return Err(KaiError::corrupt(format!("「{name}」の{what}が、写し始めたときの元と合いません: {d}")));
                }
            }
            let contents = Store::open(&staging)?.check_all()?;
            if contents.id != id {
                return Err(KaiError::corrupt("作品の ID が合いません"));
            }
            let r = Record {
                format: "kai.takeover".into(),
                version: 1,
                at: time::now(),
                from: from.to_string_lossy().into_owned(),
                project: name.into(),
                contents: contents.clone(),
                files: before.files.clone(),
            };
            write_atomic(&record, &serde_json::to_vec_pretty(&r).map_err(|e| KaiError::new("internal", e.to_string()))?)?;
            publish(&staging, &target)?;
            Ok(contents)
        })();
        if made.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        Ok(said(Outcome::Copied, &before.files, Some(made?), vec![]))
    }
}

/// 名前の変更 1 回で公開する。ウイルス対策などが一瞬つかんでいる場合だけ、短くやり直す。
fn publish(staging: &Path, target: &Path) -> Result<()> {
    let mut tries = 0;
    loop {
        if target.exists() {
            return Err(KaiError::new("already_exists", "同じ名前の作品が、先にできました。上書きはしません"));
        }
        match fs::rename(staging, target) {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && tries < 40 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            r => return Ok(r?),
        }
    }
}

/// 置き場にある作品のフォルダ名。
fn projects(root: &Path) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for e in fs::read_dir(root)? {
        let e = e?;
        if e.path().join("project.json").is_file() || e.path().join("project.json.bak").is_file() {
            out.push(e.file_name().into_string().map_err(|_| KaiError::invalid("読めない名前のフォルダがあります"))?);
        }
    }
    out.sort();
    Ok(out)
}

fn project_id(root: &Path) -> Result<String> {
    let read = |n: &str| -> Option<String> {
        let v: Value = serde_json::from_slice(&fs::read(paths::resolve(root, n).ok()?).ok()?).ok()?;
        v["id"].as_str().filter(|i| valid_id(i, "prj")).map(String::from)
    };
    read("project.json").or_else(|| read("project.json.bak")).ok_or_else(|| KaiError::corrupt("作品の ID を読めません"))
}

struct Survey {
    dirs: Vec<String>,
    files: Files,
}

/// 作品の全ファイル。ロックだけは、使用中だと読めないうえに中身が無いので除く。
fn survey(root: &Path) -> Result<Survey> {
    let mut out = Survey { dirs: vec![], files: Files::new() };
    let mut stack = vec![String::new()];
    while let Some(d) = stack.pop() {
        let dir = if d.is_empty() { root.to_path_buf() } else { paths::resolve(root, &d)? };
        for e in fs::read_dir(dir)? {
            let e = e?;
            let name = e.file_name().into_string().map_err(|_| KaiError::invalid("読めない名前のファイルがあります"))?;
            let rel = if d.is_empty() { name } else { format!("{d}/{name}") };
            let meta = fs::symlink_metadata(e.path())?;
            if paths::is_link(&meta) {
                return Err(KaiError::denied(format!("リンクやジャンクションを含む作品は引き継げません: {rel}")));
            }
            if meta.is_dir() {
                out.dirs.push(rel.clone());
                stack.push(rel);
            } else if rel != ".lock" && !(rel.starts_with("jobs/") && rel.ends_with("/owner.lock")) {
                let (sha256, bytes) = sha256_file(&e.path())?;
                out.files.insert(rel, FileMark { sha256, bytes });
            }
        }
    }
    out.dirs.sort();
    Ok(out)
}

fn differences(old: &Files, now: &Files) -> Vec<String> {
    let mut out: Vec<String> = old
        .iter()
        .filter_map(|(k, v)| match now.get(k) {
            None => Some(format!("{k} がありません")),
            Some(n) if n != v => Some(format!("{k} の中身が違います")),
            Some(_) => None,
        })
        .collect();
    out.extend(now.keys().filter(|k| !old.contains_key(*k)).map(|k| format!("{k} が増えています")));
    out
}

/// 持ち主がロックを握っているジョブがあるか。記録は変えない。
fn has_running_job(root: &Path) -> Result<bool> {
    let jobs = paths::resolve(root, "jobs")?;
    if !jobs.is_dir() {
        return Ok(false);
    }
    for e in fs::read_dir(jobs)? {
        let lock = e?.path().join("owner.lock");
        if lock.is_file() && lock_file(&lock, Duration::ZERO)?.is_none() {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Store {
    /// たどれる版と、記録のある全ファイルを照合する。何も書かない。
    fn check_all(&self) -> Result<Contents> {
        let snap = self.load()?;
        if let Some(w) = snap.warnings.first() {
            return Err(KaiError::corrupt(format!("元の作品が壊れています: {w}")));
        }
        let p = &snap.project;
        // 版の番号は親に向かって必ず減る。記録したハッシュと照合して読むので、終わらない輪にはならない
        let chain = |head: &HeadRef, redo: &[HeadRef], parent: &dyn Fn(&HeadRef) -> Result<Option<HeadRef>>| -> Result<usize> {
            let mut seen = std::collections::HashSet::new();
            for h in std::iter::once(head).chain(redo) {
                let mut at = Some(h.clone());
                while let Some(h) = at.filter(|h| !seen.contains(&h.seq)) {
                    at = parent(&h)?;
                    seen.insert(h.seq);
                }
            }
            Ok(seen.len())
        };
        let scenes = chain(&p.head, &p.redo, &|h| Ok(self.read_state(h)?.parent))?;
        for w in &p.worlds {
            if let Some(m) = self.load_world(p, &w.id)?.2.first() {
                return Err(KaiError::corrupt(format!("元の世界が壊れています: {m}")));
            }
            chain(&w.head, &w.redo, &|h| Ok(self.world_version(&w.id, h)?.parent))?;
        }
        let mut revisions = 0;
        for e in fs::read_dir(self.path("revisions")?)? {
            let id = e?.file_name().to_string_lossy().into_owned();
            if !valid_id(&id, "rev") {
                continue;
            }
            for f in &self.revision(&id)?.files {
                let (sha, _) = sha256_file(&self.path(&format!("revisions/{id}/{}", f.name))?)?;
                if sha != f.sha256 {
                    return Err(KaiError::corrupt(format!("元のリビジョン {id} の {} が、保存後に書き換えられています", f.name)));
                }
            }
            revisions += 1;
        }
        let mut finals = 0;
        let decided = self.path("finals")?;
        if decided.is_dir() {
            for e in fs::read_dir(decided)? {
                let id = e?.file_name().to_string_lossy().into_owned();
                if valid_id(&id, "ast") && self.last_final(&id)?.is_some_and(|f| f.revision_id.is_some()) {
                    finals += 1;
                }
            }
        }
        Ok(Contents {
            id: p.id.clone(),
            format_version: p.format_version,
            generation: p.generation,
            scenes,
            revisions,
            worlds: p.worlds.len(),
            reviews: self.reviews()?.len(),
            finals,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_shown_without_the_name_of_the_user() {
        if std::env::var_os("LOCALAPPDATA").is_some() {
            assert_eq!(short(&standard_workspace()), r"%LOCALAPPDATA%\Kai\Works");
        }
        if std::env::var_os("USERPROFILE").is_some() {
            assert_eq!(short(&previous_workspace()), r"%USERPROFILE%\KaiProjects");
        }
        assert_eq!(short(Path::new(r"D:\作品")), r"D:\作品");
    }

    // Integrity: INV-016
    #[test]
    fn a_copy_private_to_an_ai_app_is_recognized() {
        for (p, private) in [
            (r"\\?\C:\Users\a\AppData\Local\Packages\Claude_x\LocalCache\Local\Kai\Works", true),
            (r"\\?\C:\Users\a\AppData\Local\Kai\Works", false),
            (r"D:\Packages\LocalCache\Works", false),
        ] {
            assert_eq!(is_private_copy(Path::new(p)), private, "{p}");
        }
    }
}
