use crate::bench;
use kai_core::geom::{Material, Primitive, Transform};
use kai_core::model::*;
use kai_core::service::{About, Created, ImportParams, Imported, JobOptions, NodePatch};
use kai_core::store::sha256_file;
use kai_core::{Edit, Kai, Store, paths};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

fn recipe(x: f32) -> Recipe {
    Recipe { primitive: Primitive::Box { size: [x, 1.0, 1.0] }, material: Material::default() }
}

fn add(kai: &Kai, s: &Store, x: f32) -> Created {
    kai.create_primitive(s, &Edit::default(), "箱", recipe(x), Transform::default(), About::default()).unwrap()
}

fn tree(root: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() {
                stack.push(e.path());
            } else if e.file_name() != ".lock" {
                out.insert(e.path().strip_prefix(root).unwrap().to_string_lossy().into_owned(), sha256_file(&e.path()).unwrap().0);
            }
        }
    }
    out
}

// Integrity: INV-002
#[test]
fn revisions_survive_restart_and_can_be_switched() {
    let b = bench();
    let one = add(&b.kai, &b.store, 2.0);
    let two = b
        .kai
        .revise_primitive(
            &b.store,
            &Edit { base_generation: Some(one.generation), ..Default::default() },
            &one.asset_id,
            recipe(3.0),
            About { note: "幅を広げる".into(), prompt: Some("もっと広く".into()) },
        )
        .unwrap();
    let before = b.kai.inspect_scene(&b.store).unwrap();
    // 別のプロセスで開いたのと同じ状態から読み直す
    let kai = Kai::new(b.dir.path().join("ws"), "ui");
    let s = kai.open_project("試作").unwrap();
    assert_eq!(kai.inspect_scene(&s).unwrap(), before);
    let revs = s.revisions(&one.asset_id).unwrap();
    assert_eq!(revs.iter().map(|r| (r.number, r.measurement.size[0])).collect::<Vec<_>>(), [(1, 2.0), (2, 3.0)]);
    assert_eq!(revs[1].parent.as_ref(), Some(&one.revision_id));
    assert_eq!(revs[1].provenance.prompt.as_deref(), Some("もっと広く"));
    kai.set_current(&s, &Edit::default(), &one.asset_id, &one.revision_id).unwrap();
    assert_eq!(s.load().unwrap().state.assets[0].current, one.revision_id);
    assert_eq!(kai.inspect_revision(&s, &two.revision_id).unwrap()["matches_record"], true);
}

// Integrity: INV-002
#[test]
fn a_failure_at_any_step_leaves_the_project_intact() {
    for point in ["revision.file", "revision.publish", "commit.state", "commit.head"] {
        let b = bench();
        let one = add(&b.kai, &b.store, 2.0);
        let glb = b.kai.export_scene(&b.store, "a.glb").unwrap()["path"].as_str().unwrap().to_string();
        let before = b.store.load().unwrap();
        let files = tree(b.store.root());
        let broken =
            b.store.clone().with_fault(Arc::new(move |p| if p == point { Err(std::io::Error::other("注入した障害")) } else { Ok(()) }));
        let p = ImportParams {
            path: glb,
            source_path: None,
            solid_path: None,
            made_with: None,
            name: None,
            asset_id: Some(one.asset_id.clone()),
            prompt: None,
            note: None,
        };
        assert!(b.kai.import(&broken, &Edit::default(), p.clone(), JobOptions::default()).is_err(), "{point}");
        let s = Store::open(b.store.root()).unwrap();
        let after = s.load().unwrap();
        assert_eq!((after.project.generation, &after.state), (before.project.generation, &before.state), "{point}");
        assert!(after.warnings.is_empty());
        for (f, h) in files.iter().filter(|(f, _)| !f.ends_with(".bak")) {
            assert_eq!(tree(s.root()).get(f), Some(h), "{point}: {f}");
        }
        // 失敗のあとでも同じ操作をやり直せる
        assert!(matches!(b.kai.import(&s, &Edit::default(), p, JobOptions::default()), Ok(Imported::Done(_))), "{point}");
    }
}

// Integrity: INV-002
#[test]
fn a_damaged_head_falls_back_to_the_previous_save() {
    let b = bench();
    let one = add(&b.kai, &b.store, 2.0);
    add(&b.kai, &b.store, 3.0);
    std::fs::write(b.store.root().join("project.json"), b"{ broken").unwrap();
    let s = Store::open(b.store.root()).unwrap().load().unwrap();
    assert_eq!(s.state.assets.len(), 1);
    assert_eq!(s.state.assets[0].id, one.asset_id);
    assert_eq!(s.warnings.len(), 1);
}

// Integrity: INV-002
#[test]
fn a_newer_format_is_refused_without_changes() {
    let b = bench();
    let p = b.store.root().join("project.json");
    let text = std::fs::read_to_string(&p).unwrap().replace("\"format_version\": 1", "\"format_version\": 99");
    std::fs::write(&p, &text).unwrap();
    assert_eq!(Store::open(b.store.root()).err().unwrap().code, "unsupported");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), text);
}

// Integrity: INV-001
#[test]
fn history_is_append_only_and_undo_deletes_nothing() {
    let b = bench();
    let one = add(&b.kai, &b.store, 2.0);
    b.kai.revise_primitive(&b.store, &Edit::default(), &one.asset_id, recipe(3.0), About::default()).unwrap();
    b.kai.remove_node(&b.store, &Edit::default(), one.node_id.as_ref().unwrap()).unwrap();
    let files = tree(b.store.root());
    for _ in 0..3 {
        b.kai.undo(&b.store, None).unwrap();
    }
    assert!(b.store.load().unwrap().state.assets.is_empty());
    assert_eq!(b.kai.undo(&b.store, None).unwrap_err().code, "nothing_to_undo");
    for _ in 0..2 {
        b.kai.redo(&b.store, None).unwrap();
    }
    assert_eq!(b.store.load().unwrap().state.nodes.len(), 1);
    // 取り消したあとに別の編集をしても、古い版は上書きされない
    add(&b.kai, &b.store, 9.0);
    let now = tree(b.store.root());
    for (f, h) in files.iter().filter(|(f, _)| !f.starts_with("project.json")) {
        assert_eq!(now.get(f), Some(h), "{f}");
    }
}

// Integrity: INV-001
#[test]
fn originals_and_exports_are_never_overwritten() {
    let b = bench();
    add(&b.kai, &b.store, 2.0);
    b.kai.export_scene(&b.store, "a.glb").unwrap();
    let h = sha256_file(&b.store.root().join("exports/a.glb")).unwrap();
    assert_eq!(b.kai.export_scene(&b.store, "a.glb").unwrap_err().code, "already_exists");
    assert_eq!(sha256_file(&b.store.root().join("exports/a.glb")).unwrap(), h);
    assert_eq!(b.kai.create_project("試作").err().unwrap().code, "already_exists");
    // 取り込みは複製で、同名でも元を残す
    let outside = b.dir.path().join("car.glb");
    std::fs::copy(b.store.root().join("exports/a.glb"), &outside).unwrap();
    assert_eq!(b.kai.copy_into_imports(&b.store, &outside).unwrap(), "imports/car.glb");
    assert_eq!(b.kai.copy_into_imports(&b.store, &outside).unwrap(), "imports/car-1.glb");
    assert_eq!(sha256_file(&outside).unwrap(), h);
}

// Integrity: INV-001, INV-008
#[test]
fn a_tampered_original_is_detected_and_not_used() {
    let b = bench();
    add(&b.kai, &b.store, 2.0);
    b.kai.export_scene(&b.store, "a.glb").unwrap();
    let p = ImportParams {
        path: "exports/a.glb".into(),
        source_path: None,
        solid_path: None,
        made_with: None,
        name: None,
        asset_id: None,
        prompt: None,
        note: None,
    };
    let Imported::Done(c) = b.kai.import(&b.store, &Edit::default(), p, JobOptions::default()).unwrap() else { panic!() };
    let rev = b.store.revision(&c.revision_id).unwrap();
    assert_eq!(rev.status, kai_core::geom::CheckStatus::Unverified);
    let f = b.store.root().join(format!("revisions/{}/display.glb", c.revision_id));
    let mut bytes = std::fs::read(&f).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&f, bytes).unwrap();
    assert_eq!(b.store.load_model(&rev).unwrap_err().code, "corrupt");
}

// Integrity: INV-003
#[test]
fn stale_edits_are_refused() {
    let b = bench();
    let c = add(&b.kai, &b.store, 2.0);
    let node = c.node_id.unwrap();
    let human = NodePatch { name: Some("人が付けた名前".into()), ..Default::default() };
    b.kai.update_node(&b.store, &Edit { base_generation: Some(c.generation), ..Default::default() }, &node, human).unwrap();
    let stale = NodePatch { name: Some("古い AI".into()), ..Default::default() };
    let e = b.kai.update_node(&b.store, &Edit { base_generation: Some(c.generation), ..Default::default() }, &node, stale).unwrap_err();
    assert_eq!(e.code, "conflict");
    assert_eq!(b.store.load().unwrap().state.nodes[0].name, "人が付けた名前");
}

// Integrity: INV-004
#[test]
fn resending_a_request_applies_it_once() {
    let b = bench();
    let e = Edit { request_id: Some("r1".into()), payload: "箱 2m".into(), ..Default::default() };
    let make = |e: &Edit| b.kai.create_primitive(&b.store, e, "箱", recipe(2.0), Transform::default(), About::default());
    let first = make(&e).unwrap();
    assert_eq!(make(&e).unwrap().revision_id, first.revision_id);
    assert_eq!(b.store.load().unwrap().state.nodes.len(), 1);
    assert_eq!(b.store.revisions(&first.asset_id).unwrap().len(), 1);
    assert_eq!(make(&Edit { payload: "違う内容".into(), ..e }).unwrap_err().code, "idempotency_mismatch");
}

// Integrity: INV-004
#[test]
fn parallel_writers_lose_nothing() {
    let b = bench();
    std::thread::scope(|sc| {
        for i in 0..8 {
            let (kai, s) = (&b.kai, &b.store);
            sc.spawn(move || add(kai, s, 1.0 + i as f32));
        }
    });
    let s = b.store.load().unwrap();
    assert_eq!((s.state.nodes.len(), s.project.generation), (8, 9));
}

// Integrity: INV-006
#[test]
fn paths_outside_the_project_are_refused() {
    let b = bench();
    let secret = b.dir.path().join("secret.glb");
    std::fs::write(&secret, b"glTF").unwrap();
    let abs = secret.to_string_lossy().into_owned();
    for p in [
        "../secret.glb",
        "..\\..\\secret.glb",
        "imports/../../secret.glb",
        "/secret.glb",
        "C:/Windows/win.ini",
        "C:secret",
        "\\\\server\\share\\x.glb",
        "\\\\?\\C:\\x",
        "imports/a.glb:stream",
        "imports/NUL",
        "imports/com1.glb",
        "imports/x. ",
        "",
        "imports//x",
        "./x",
        &abs,
    ] {
        assert_eq!(b.store.path(p).unwrap_err().code, "path_denied", "{p}");
        let q = ImportParams {
            path: p.into(),
            source_path: None,
            solid_path: None,
            made_with: None,
            name: None,
            asset_id: None,
            prompt: None,
            note: None,
        };
        assert!(b.kai.import(&b.store, &Edit::default(), q, JobOptions::default()).is_err(), "{p}");
    }
    for n in ["..", "a/b", "a\\b", "C:", "nul", " x", "x.", ".x", ""] {
        assert!(b.kai.open_project(n).is_err(), "{n}");
        assert!(paths::check_name(n).is_err(), "{n}");
        assert!(b.kai.export_scene(&b.store, n).is_err());
    }
    assert!(b.store.path("imports/車 1.glb").is_ok());
}

// Integrity: INV-006
#[cfg(windows)]
#[test]
fn junctions_out_of_the_project_are_refused() {
    let b = bench();
    let outside = b.dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("x.glb"), b"glTF").unwrap();
    let link = b.store.root().join("imports").join("link");
    // 管理者権限なしで作れるジャンクションで確かめる
    let ok = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&link).arg(&outside).output().unwrap().status.success();
    assert!(ok, "ジャンクションを作れませんでした");
    assert_eq!(b.store.path("imports/link/x.glb").unwrap_err().code, "path_denied");
    assert_eq!(b.store.path("imports/link/new.glb").unwrap_err().code, "path_denied");
}

#[test]
fn a_moved_project_folder_still_opens() {
    let b = bench();
    let c = add(&b.kai, &b.store, 2.0);
    let to = b.dir.path().join("別の場所");
    std::fs::rename(b.store.root(), &to).unwrap();
    let s = Store::open(&to).unwrap();
    assert_eq!(s.revision(&c.revision_id).unwrap().measurement.size[0], 2.0);
    let text = std::fs::read_to_string(to.join("project.json")).unwrap();
    assert!(!text.contains("Temp") && !text.contains(":\\\\"));
}

// Integrity: INV-001, INV-006, INV-008
#[test]
fn cad_originals_and_solids_are_kept_beside_the_mesh() {
    let b = bench();
    add(&b.kai, &b.store, 2.0);
    b.kai.export_scene(&b.store, "a.glb").unwrap();
    let dir = b.store.root().join("imports");
    std::fs::write(dir.join("p.sc"), b"parametric").unwrap();
    std::fs::write(dir.join("p.step"), b"ISO-10303-21;").unwrap();
    let p = |source: &str, solid: &str| ImportParams {
        path: "exports/a.glb".into(),
        source_path: Some(source.into()),
        solid_path: Some(solid.into()),
        made_with: Some("SolidCraft 0.75.0".into()),
        name: None,
        asset_id: None,
        prompt: None,
        note: None,
    };
    let go = |p| b.kai.import(&b.store, &Edit::default(), p, JobOptions::default());
    let Imported::Done(c) = go(p("imports/p.sc", "imports/p.step")).unwrap() else { panic!() };
    let r = b.store.revision(&c.revision_id).unwrap();
    for (role, bytes) in [(FileRole::Source, &b"parametric"[..]), (FileRole::Solid, b"ISO-10303-21;")] {
        assert_eq!(std::fs::read(b.store.revision_file(&r, role).unwrap()).unwrap(), bytes);
    }
    assert_eq!((r.provenance.engine_version.as_str(), r.status), ("SolidCraft 0.75.0", kai_core::geom::CheckStatus::Unverified));
    assert_eq!(go(p("../../x.sc", "imports/p.step")).err().unwrap().code, "path_denied");
    assert_eq!(go(p("imports/p.sc", "imports/p.sc")).err().unwrap().code, "unsupported");
}

// Integrity: INV-006
#[cfg(windows)]
#[test]
fn internal_folders_that_are_junctions_are_refused() {
    let link = |to: &Path, at: &Path| {
        assert!(std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(at).arg(to).output().unwrap().status.success());
    };
    for name in ["states", "revisions", "jobs", "derived", "exports", "work", "imports"] {
        let b = bench();
        let c = add(&b.kai, &b.store, 2.0);
        let outside = b.dir.path().join("outside");
        // 中身ごと外へ移し、元の場所をジャンクションにする
        std::fs::rename(b.store.root().join(name), &outside).unwrap();
        link(&outside, &b.store.root().join(name));
        let before = tree(&outside);
        assert_eq!(b.kai.open_project("試作").err().unwrap().code, "path_denied", "{name}");
        // 開いたあとに差し替えられた場合も、外へ書かない
        let r = b.kai.revise_primitive(&b.store, &Edit::default(), &c.asset_id, recipe(3.0), About::default());
        assert_eq!(r.is_err(), ["states", "revisions"].contains(&name), "{name}");
        assert_eq!(tree(&outside), before, "{name}");
        std::fs::remove_dir(b.store.root().join(name)).unwrap();
    }
}

// Integrity: INV-008
#[test]
fn inspection_rechecks_the_file_even_after_it_was_shown() {
    let b = bench();
    add(&b.kai, &b.store, 2.0);
    b.kai.export_scene(&b.store, "a.glb").unwrap();
    let p = ImportParams {
        path: "exports/a.glb".into(),
        source_path: None,
        solid_path: None,
        made_with: None,
        name: None,
        asset_id: None,
        prompt: None,
        note: None,
    };
    let Imported::Done(c) = b.kai.import(&b.store, &Edit::default(), p, JobOptions::default()).unwrap() else { panic!() };
    // 1 度表示して、形状を覚えさせる
    b.kai.model(&b.store, &b.store.revision(&c.revision_id).unwrap()).unwrap();
    assert_eq!(b.kai.inspect_revision(&b.store, &c.revision_id).unwrap()["matches_record"], true);
    std::fs::write(b.store.root().join(format!("revisions/{}/display.glb", c.revision_id)), b"broken").unwrap();
    assert_eq!(b.kai.inspect_revision(&b.store, &c.revision_id).unwrap_err().code, "corrupt");
}

// Integrity: INV-002, INV-004
#[test]
fn a_request_lost_with_a_damaged_state_can_be_sent_again() {
    let b = bench();
    add(&b.kai, &b.store, 2.0);
    let e = Edit { request_id: Some("r".into()), payload: "箱".into(), ..Default::default() };
    let make = || b.kai.create_primitive(&b.store, &e, "箱", recipe(3.0), Transform::default(), About::default());
    let first = make().unwrap();
    let p = b.store.load().unwrap().project;
    std::fs::write(b.store.root().join(format!("states/{:06}.json", p.head.seq)), b"broken").unwrap();
    let back = b.store.load().unwrap();
    assert_eq!((back.state.nodes.len(), back.warnings.len(), back.project.generation), (1, 1, p.generation));
    // 失われた依頼を送り直せば、もう一度作られる
    assert_ne!(make().unwrap().revision_id, first.revision_id);
    let now = b.store.load().unwrap();
    assert_eq!((now.state.nodes.len(), now.warnings.len()), (2, 0));
    assert!(now.project.generation > p.generation);
}

/// 記録を差し替えている瞬間に読んでも、「作品の外」と取り違えない。
#[test]
fn a_file_being_replaced_is_still_inside_the_project() {
    let b = bench();
    let path = b.store.path("derived/x.json").unwrap();
    let stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            for i in 0..600 {
                kai_core::store::write_atomic(&path, format!("{i}").as_bytes()).unwrap();
            }
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        let mut bad = std::collections::BTreeMap::new();
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            if let Err(e) = b.store.path("derived/x.json") {
                *bad.entry(e.to_string()).or_insert(0) += 1;
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    });
}
