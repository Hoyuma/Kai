use crate::{Bench, bench};
use kai_core::blender::{PartSpec, Shape};
use kai_core::geom::{CheckStatus, Material, Primitive};
use kai_core::job::{Job, JobStatus};
use kai_core::model::{FileRole, Recipe};
use kai_core::service::{About, GenerateParams, JobOptions, RenderParams};
use kai_core::{Edit, KaiError, Store};
use std::time::Duration;

fn params(name: &str, asset: Option<String>) -> GenerateParams {
    let part = PartSpec {
        name: name.into(),
        shape: Shape::Box,
        size: [4.0, 1.5, 2.0],
        loft: None,
        location: [0.0; 3],
        rotation_deg: [0.0; 3],
        segments: 32,
        bevel: None,
        cuts: vec![],
        material: Material::default(),
    };
    GenerateParams {
        name: Some("車".into()), asset_id: asset, edits: vec![], parts: vec![part], prompt: Some("赤い車".into()), note: None
    }
}

fn start(b: &Bench, name: &str) -> Job {
    b.kai.generate(&b.store, params(name, None), JobOptions::default()).unwrap()
}

fn done(b: &Bench, j: &Job) -> Job {
    let j = b.kai.wait_job(&b.store, &j.id, Duration::from_secs(20)).unwrap();
    assert!(j.status.is_done(), "{j:?}");
    j
}

fn rev(b: &Bench, j: &Job) -> kai_core::model::Revision {
    b.store.revision(j.result.as_ref().unwrap()["revision_id"].as_str().unwrap()).unwrap()
}

// Integrity: INV-008, INV-010
#[test]
fn a_successful_job_registers_original_display_and_provenance() {
    let b = bench();
    let j = done(&b, &start(&b, "車体"));
    assert_eq!(j.status, JobStatus::Succeeded, "{j:?}");
    let r = rev(&b, &j);
    assert_eq!(
        (r.status, r.provenance.engine.as_str(), r.provenance.prompt.as_deref(), r.provenance.job_id.as_ref()),
        (CheckStatus::Pass, "blender", Some("赤い車"), Some(&j.id))
    );
    assert!(b.store.revision_file(&r, FileRole::Source).is_ok() && b.store.revision_file(&r, FileRole::Display).is_ok());
    assert_eq!(b.store.load().unwrap().state.nodes.len(), 1);
    // 子プロセスに利用者の環境を渡していない
    let log = b.store.job_log(&j.id, 100_000).unwrap();
    assert!(log.contains("ENV SystemRoot") || cfg!(not(windows)));
    for k in ["ENV PATH", "ENV Path", "ENV CARGO", "ENV USERNAME", "TOKEN", "KEY"] {
        assert!(!log.contains(k), "{k}\n{log}");
    }
}

// Integrity: INV-007, INV-002
#[test]
fn failures_are_explained_and_leave_the_project_usable() {
    let b = bench();
    let before = b.store.load().unwrap();
    for (name, code) in
        [("crash", "engine_failed"), ("error", "engine_failed"), ("silent", "engine_failed"), ("broken-glb", "invalid_file")]
    {
        let j = done(&b, &start(&b, name));
        assert_eq!((j.status, j.error.as_ref().unwrap().code.as_str()), (JobStatus::Failed, code), "{name}");
        assert!(j.result.is_none());
    }
    let after = b.store.load().unwrap();
    assert_eq!((after.state, after.project.generation), (before.state, before.project.generation));
    let r = Recipe { primitive: Primitive::Box { size: [1.0; 3] }, material: Material::default() };
    b.kai.create_primitive(&b.store, &Edit::default(), "箱", r, Default::default(), About::default()).unwrap();
}

// Integrity: INV-007
#[test]
fn everything_but_blender_works_without_blender() {
    let mut b = bench();
    b.kai = b.kai.with_blender(Err(KaiError::new("disabled", "Blender がありません")));
    assert_eq!(b.kai.generate(&b.store, params("車体", None), JobOptions::default()).unwrap_err().code, "disabled");
    assert!(b.store.jobs().unwrap().is_empty());
    let r = Recipe { primitive: Primitive::Sphere { radius: 1.0, segments: 16 }, material: Material::default() };
    b.kai.create_primitive(&b.store, &Edit::default(), "球", r, Default::default(), About::default()).unwrap();
    b.kai.export_scene(&b.store, "a.glb").unwrap();
    assert_eq!(b.kai.engines()[1]["status"], "unavailable");
}

// Integrity: INV-008
#[test]
fn wrong_or_missing_measurements_are_not_reported_as_verified() {
    let b = bench();
    let wrong = rev(&b, &done(&b, &start(&b, "wrong-size")));
    assert_eq!(wrong.status, CheckStatus::Fail);
    assert!(wrong.checks.iter().any(|c| c.id == "request.part" && c.status == CheckStatus::Fail));
    let missing = rev(&b, &done(&b, &start(&b, "no-measure")));
    assert_eq!(missing.status, CheckStatus::Unverified);
}

// Integrity: INV-008
#[test]
fn a_part_with_the_wrong_orientation_fails_even_if_size_and_position_match() {
    let b = bench();
    let check = |name: &str| {
        let mut p = params(name, None);
        (p.parts[0].rotation_deg, p.parts[0].location) = ([0.0, 90.0, 10.0], [1.0, 2.0, 3.0]);
        let j = b.kai.generate(&b.store, p, JobOptions::default()).unwrap();
        rev(&b, &done(&b, &j)).status
    };
    assert_eq!((check("車体"), check("unturned")), (CheckStatus::Pass, CheckStatus::Fail));
}

// Integrity: INV-012
#[test]
fn cancel_stops_the_whole_process_tree() {
    let b = bench();
    let j = start(&b, "hang");
    let pid_file = b.store.root().join(format!("jobs/{}/grandchild.pid", j.id));
    for _ in 0..200 {
        if pid_file.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(50));
    let pid = std::fs::read_to_string(&pid_file).unwrap();
    // 無関係なプロセスは止まらないことも確かめる
    let mut other = std::process::Command::new(env!("CARGO_BIN_EXE_kai-fake-blender")).arg("--sleep").spawn().unwrap();
    b.store.request_cancel(&j.id).unwrap();
    let j = done(&b, &j);
    assert_eq!(j.status, JobStatus::Cancelled);
    if cfg!(windows) {
        let out = std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
        assert!(!String::from_utf8_lossy(&out.stdout).contains("kai-fake"), "孫プロセスが残っています");
    }
    assert!(other.try_wait().unwrap().is_none());
    other.kill().unwrap();
    other.wait().unwrap();
    assert!(b.store.load().unwrap().state.nodes.is_empty());
}

// Integrity: INV-003
#[test]
fn a_late_ai_result_does_not_replace_a_newer_human_edit() {
    let b = bench();
    let first = done(&b, &start(&b, "車体"));
    let asset = first.result.as_ref().unwrap()["asset_id"].as_str().unwrap().to_string();
    let slow = b.kai.generate(&b.store, params("slow", Some(asset.clone())), JobOptions::default()).unwrap();
    // 実行中に、人が別の修正版を先に採用する
    let glb = std::fs::read(b.store.revision_file(&rev(&b, &first), FileRole::Display).unwrap()).unwrap();
    std::fs::write(b.store.root().join("imports/human.glb"), glb).unwrap();
    let p = kai_core::service::ImportParams {
        path: "imports/human.glb".into(),
        source_path: None,
        solid_path: None,
        made_with: None,
        name: None,
        asset_id: Some(asset.clone()),
        prompt: None,
        note: Some("人の修正".into()),
    };
    let kai_core::service::Imported::Done(human) = b.kai.import(&b.store, &Edit::default(), p, JobOptions::default()).unwrap() else {
        panic!()
    };
    let slow = done(&b, &slow);
    assert_eq!(slow.status, JobStatus::Succeeded);
    assert_eq!(slow.result.as_ref().unwrap()["activated"], false);
    assert_eq!(b.store.load().unwrap().state.assets[0].current, human.revision_id);
    // 結果は捨てず、選べる版として残る
    assert_eq!(b.store.revisions(&asset).unwrap().len(), 3);
    assert!(slow.warnings.iter().any(|w| w.contains("切り替えていません")));
}

// Integrity: INV-004
#[test]
fn resending_a_job_does_not_run_it_twice() {
    let b = bench();
    let opt = || JobOptions { request_id: Some("job-1".into()), retry_of: None };
    let ids: Vec<String> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..4).map(|_| s.spawn(|| b.kai.generate(&b.store, params("slow", None), opt()).unwrap().id)).collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert!(ids.iter().all(|i| *i == ids[0]));
    let j = b.store.job(&ids[0]).unwrap();
    done(&b, &j);
    assert_eq!(b.kai.generate(&b.store, params("slow", None), opt()).unwrap().status, JobStatus::Succeeded);
    assert_eq!((b.store.jobs().unwrap().len(), b.store.load().unwrap().state.nodes.len()), (1, 1));
    assert_eq!(b.kai.generate(&b.store, params("別の内容", None), opt()).unwrap_err().code, "idempotency_mismatch");
}

// Integrity: INV-002
#[test]
fn a_job_whose_owner_died_is_marked_interrupted_and_can_be_retried() {
    let b = bench();
    let j = done(&b, &start(&b, "車体"));
    // 実行中のまま持ち主が消えた記録を作る
    let mut dead = Job { status: JobStatus::Running, finished_at: None, result: None, retry_of: None, ..j };
    dead.id = format!("job_{}", "a".repeat(32));
    let dir = b.store.root().join("jobs").join(&dead.id);
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("owner.lock"), b"").unwrap();
    std::fs::write(dir.join("job.json"), serde_json::to_vec(&dead).unwrap()).unwrap();
    let s = Store::open(b.store.root()).unwrap();
    assert_eq!(s.job(&dead.id).unwrap().status, JobStatus::Interrupted);
    let again = done(&b, &b.kai.retry(&s, &dead.id, None).unwrap());
    assert_eq!((again.status, again.retry_of.as_ref()), (JobStatus::Succeeded, Some(&dead.id)));
}

#[test]
fn heavy_jobs_run_one_at_a_time_and_queued_jobs_can_be_cancelled() {
    let b = bench();
    let first = start(&b, "hang");
    std::thread::sleep(Duration::from_millis(500));
    let second = start(&b, "車体");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(b.store.job(&second.id).unwrap().status, JobStatus::Queued);
    b.store.request_cancel(&second.id).unwrap();
    assert_eq!(done(&b, &second).status, JobStatus::Cancelled);
    // 終了処理は、自分のジョブを止めてから戻る
    b.kai.shutdown();
    assert_eq!(b.store.job(&first.id).unwrap().status, JobStatus::Cancelled);
}

#[test]
fn render_goes_to_derived() {
    let b = bench();
    let r = rev(&b, &done(&b, &start(&b, "車体")));
    let p: RenderParams = serde_json::from_value(serde_json::json!({"revision_id": r.id})).unwrap();
    let j = done(&b, &b.kai.render(&b.store, p, JobOptions::default()).unwrap());
    let path = j.result.unwrap()["path"].as_str().unwrap().to_string();
    assert!(path.starts_with("derived/") && b.store.path(&path).unwrap().is_file());
}

// Integrity: INV-006
#[cfg(windows)]
#[test]
fn job_files_that_are_links_are_neither_read_nor_written() {
    let b = bench();
    let j = done(&b, &start(&b, "車体"));
    let secret = b.dir.path().join("secret.txt");
    std::fs::write(&secret, "ひみつ").unwrap();
    let dir = b.store.root().join("jobs").join(&j.id);
    // ファイルのリンクは、開発者モードか管理者でないと作れない。作れない環境では、フォルダのジャンクションで同じ経路を確かめる
    let link = |name: &str| {
        let at = dir.join(name);
        let _ = std::fs::remove_file(&at);
        if std::os::windows::fs::symlink_file(&secret, &at).is_err() {
            let ok = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&at)
                .arg(b.dir.path())
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "リンクを作れません");
        }
    };
    link("log.txt");
    assert_eq!(b.store.job_log(&j.id, 1000).unwrap_err().code, "path_denied");
    link("cancel");
    // 実行中に見せかけて、中止のファイルを書かせる
    let running = Job { status: JobStatus::Running, finished_at: None, ..j.clone() };
    std::fs::write(dir.join("job.json"), serde_json::to_vec(&running).unwrap()).unwrap();
    let hold = std::fs::File::options().write(true).create(true).truncate(false).open(dir.join("owner.lock")).unwrap();
    hold.lock().unwrap();
    assert_eq!(b.store.request_cancel(&j.id).unwrap_err().code, "path_denied");
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "ひみつ");
    link("job.json");
    assert_eq!(b.store.job(&j.id).unwrap_err().code, "path_denied");
}

/// 閉じる前に聞き返すための印。ほかの作品を開いていても、始めた処理が残っていれば分かる。
#[test]
fn unfinished_work_is_known_whichever_work_is_open() {
    let b = bench();
    assert!(!b.kai.working());
    let j = b.kai.generate(&b.store, params("slow", None), JobOptions::default()).unwrap();
    b.kai.create_project("ほか").unwrap();
    assert!(b.kai.working());
    assert!(!kai_core::Kai::new(b.dir.path().join("ws"), "ui").working(), "ほかの界の処理は、閉じても止まらない");
    done(&b, &j);
    for _ in 0..100 {
        if !b.kai.working() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("終わった処理が残っています");
}
