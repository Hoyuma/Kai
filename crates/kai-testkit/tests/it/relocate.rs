//! 前の置き場からの引き継ぎ (ADR 0018)。
use kai_core::Kai;
use kai_core::relocate::{Carried, Outcome};
use kai_core::store::{Store, lock_file, sha256_file};
use std::collections::BTreeMap;
use std::io::{Error, Result as Io};
use std::path::{Path, PathBuf};
use std::time::Duration;

struct Places {
    dir: tempfile::TempDir,
    old: PathBuf,
    kai: Kai,
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let t = to.join(e.file_name());
        if e.path().is_dir() { copy(&e.path(), &t) } else { assert!(std::fs::copy(e.path(), t).is_ok()) }
    }
}

/// 前の置き場に、形式 1 と形式 2 の見本を 1 つずつ置く。
fn places() -> Places {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("KaiProjects");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    copy(&fixtures.join("project-v1"), &old.join("一"));
    copy(&fixtures.join("project-v2"), &old.join("二"));
    let kai = Kai::new(dir.path().join("Works"), "cli");
    Places { old, kai, dir }
}

fn tree(root: &Path) -> BTreeMap<PathBuf, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() {
                stack.push(e.path());
            } else if e.file_name() != ".lock" {
                out.insert(e.path().strip_prefix(root).unwrap().to_path_buf(), sha256_file(&e.path()).unwrap().0);
            }
        }
    }
    out
}

fn quiet(_: &str, _: &Path) -> Io<()> {
    Ok(())
}

fn go(p: &Places, copy: bool) -> Vec<Carried> {
    p.kai.take_over(&p.old, copy, &quiet).unwrap()
}

fn outcomes(l: &[Carried]) -> Vec<Outcome> {
    l.iter().map(|c| c.outcome).collect()
}

fn code(c: &Carried) -> &str {
    c.error.as_ref().map_or("", |e| e.code.as_str())
}

// Integrity: INV-001, INV-016
#[test]
fn works_are_taken_over_with_their_history_and_the_originals_stay() {
    let p = places();
    // 人が決めた決定版も、作品の一部として移る
    let first = Store::open(&p.old.join("一")).unwrap();
    let asset = first.load().unwrap().state.assets[0].clone();
    Kai::new(p.old.clone(), "ui").set_final(&first, &asset.id, Some(&asset.current), 0).unwrap();
    let before = tree(&p.old);
    assert_eq!(outcomes(&go(&p, false)), [Outcome::Waiting, Outcome::Waiting]);
    assert!(!p.kai.workspace.join("一").exists(), "確かめるだけなら写さない");

    let done = go(&p, true);
    assert_eq!(outcomes(&done), [Outcome::Copied, Outcome::Copied], "{done:?}");
    assert_eq!(tree(&p.old), before);
    for (c, format) in done.iter().zip([1, 2]) {
        let (a, b) = (Store::open(&p.old.join(&c.project)).unwrap(), p.kai.open_project(&c.project).unwrap());
        let (x, y) = (a.load().unwrap(), b.load().unwrap());
        assert_eq!((&x.project, &x.state), (&y.project, &y.state));
        assert_eq!(p.kai.inspect_scene(&a).unwrap(), p.kai.inspect_scene(&b).unwrap());
        for asset in &x.state.assets {
            assert_eq!(a.revisions(&asset.id).unwrap(), b.revisions(&asset.id).unwrap());
        }
        let k = c.contents.as_ref().unwrap();
        assert_eq!((k.format_version, k.worlds), (format, x.project.worlds.len()));
        assert!(k.revisions > 0 && k.scenes > 0);
        assert_eq!(k.finals, usize::from(format == 1));
        assert_eq!(p.kai.finals(&a).unwrap(), p.kai.finals(&b).unwrap());
        // 引き継いだ先でも続きを編集できる
        p.kai.undo(&b, None).unwrap();
    }
    assert!(!p.kai.workspace.join(".incoming").exists());
    assert_eq!(p.kai.list_projects().unwrap().len(), 2);

    // 新しい側を編集した後でも、元が変わったかどうかは引き継いだときの記録と比べる
    assert_eq!(outcomes(&go(&p, true)), [Outcome::Unchanged, Outcome::Unchanged]);
    let old = Store::open(&p.old.join("一")).unwrap();
    Kai::new(p.old.clone(), "mcp").undo(&old, None).unwrap();
    let again = go(&p, false);
    assert_eq!(outcomes(&again), [Outcome::Changed, Outcome::Unchanged]);
    assert!(again[0].changes.iter().any(|c| c.starts_with("project.json ")), "{:?}", again[0].changes);
}

// Integrity: INV-016
#[test]
fn an_incomplete_or_different_copy_is_never_published() {
    fn stop(what: &str, _: &Path) -> Io<()> {
        if what == "file" { Err(Error::other("注入した障害")) } else { Ok(()) }
    }
    fn change(what: &str, at: &Path) -> Io<()> {
        let f = at.join("project.json");
        if what == "copied" { std::fs::write(&f, [std::fs::read(&f)?, b" ".to_vec()].concat()) } else { Ok(()) }
    }
    fn lose(what: &str, at: &Path) -> Io<()> {
        if what == "copied" { std::fs::remove_file(at.join("project.json.bak")) } else { Ok(()) }
    }
    for (hook, want) in [(stop as fn(&str, &Path) -> Io<()>, "io"), (change, "corrupt"), (lose, "corrupt")] {
        let p = places();
        let before = tree(&p.old);
        let done = p.kai.take_over(&p.old, true, &hook).unwrap();
        assert_eq!(done.iter().map(code).collect::<Vec<_>>(), [want, want]);
        assert_eq!(p.kai.list_projects().unwrap(), Vec::<serde_json::Value>::new());
        assert!(!p.kai.workspace.join(".incoming").exists());
        assert_eq!(tree(&p.old), before);
        // 原因が無くなれば、そのままやり直せる
        assert_eq!(outcomes(&go(&p, true)), [Outcome::Copied, Outcome::Copied]);
    }
}

// Integrity: INV-016
#[test]
fn an_original_that_changes_while_being_copied_is_not_published() {
    let p = places();
    let old = p.old.clone();
    let hook = move |what: &str, _: &Path| {
        if what == "copied" { std::fs::write(old.join("一").join("後から.txt"), "x") } else { Ok(()) }
    };
    let done = p.kai.take_over(&p.old, true, &hook).unwrap();
    assert_eq!((code(&done[0]), done[1].outcome), ("corrupt", Outcome::Copied));
    assert!(!p.kai.workspace.join("一").exists());
}

// Integrity: INV-001, INV-016
#[test]
fn busy_damaged_or_existing_works_are_refused() {
    let p = places();
    // 同じ名前の別の作品があれば、触らない
    p.kai.create_project("一").unwrap();
    let mine = tree(&p.kai.workspace.join("一"));
    // 動いているジョブ
    let job = p.old.join("二/jobs/job_x");
    std::fs::create_dir_all(&job).unwrap();
    let running = lock_file(&job.join("owner.lock"), Duration::ZERO).unwrap().unwrap();
    let done = go(&p, true);
    assert_eq!(done.iter().map(code).collect::<Vec<_>>(), ["already_exists", "busy"]);
    assert_eq!(tree(&p.kai.workspace.join("一")), mine);
    drop(running);

    // 保存した後に書き換えられた版
    let states = p.old.join("二/states");
    let newest = std::fs::read_dir(&states).unwrap().flatten().map(|e| e.path()).max().unwrap();
    std::fs::write(&newest, "{}").unwrap();
    let done = go(&p, true);
    assert_eq!(code(&done[1]), "corrupt");
    assert!(!p.kai.workspace.join("二").exists());
}

// Integrity: INV-006, INV-016
#[cfg(windows)]
#[test]
fn links_and_overlapping_places_are_refused() {
    let p = places();
    let outside = p.dir.path().join("外");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("秘密.txt"), "x").unwrap();
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(p.old.join("一").join("imports")).arg(&outside).output();
    assert!(made.unwrap().status.success());
    let done = go(&p, true);
    assert_eq!((code(&done[0]), done[1].outcome), ("path_denied", Outcome::Copied));
    assert!(!p.kai.workspace.join("一").exists());

    for from in [p.kai.workspace.clone(), p.dir.path().to_path_buf(), p.kai.workspace.join("二")] {
        assert_eq!(p.kai.take_over(&from, true, &quiet).unwrap_err().code, "invalid_argument");
    }
    assert_eq!(p.kai.take_over(&p.dir.path().join("無い"), true, &quiet).unwrap_err().code, "not_found");
}

#[test]
fn ai_tools_have_no_way_to_take_works_over() {
    for t in kai_core::tools::all() {
        assert!(!t.name.contains("takeover") && !t.name.contains("relocate"), "{}", t.name);
    }
}
