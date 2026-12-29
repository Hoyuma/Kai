//! 品質ゲート (ADR 0006)。
//!   cargo xtask fast   Guard と不変条件の追跡だけ。作業中に何度でも
//!   cargo xtask full   fast + lint + test (PR の前に)
//!   cargo xtask lint   整形と clippy
//!   cargo xtask test   全テストと、登録したテストが本当に走ったかの確認
//!   cargo xtask e2e    実物の Blender と GPU を使うテスト (この PC でだけ)
//!   cargo xtask installer  full に合格したものから、インストーラーを作る (ADR 0018)
//!   cargo xtask cargo <引数>  cargo を 1 つだけ動かす
//! fast のほかは、PC 全体で同時に 1 つだけ動く (ADR 0019)。full e2e のように並べると、順番を持ったまま続ける

mod group;
mod guard;
mod installer;
mod manifest;
mod turn;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

// ビルドしたときの CARGO_MANIFEST_DIR は別の作業フォルダを指し得る。
fn workspace() -> PathBuf {
    let cwd = std::env::current_dir().expect("作業フォルダを開けません");
    workspace_at(&cwd).expect("界の作業フォルダで実行してください").to_path_buf()
}

fn workspace_at(cwd: &Path) -> Option<&Path> {
    cwd.ancestors().find(|p| p.join("crates/xtask/Cargo.toml").is_file() && p.join("Cargo.toml").is_file())
}

fn main() {
    let root = workspace();
    let mode = std::env::args().nth(1).unwrap_or_default();
    let mut rows = Vec::new();
    let passed = std::cell::Cell::new(true);
    let mut step = |name: &'static str, f: &mut dyn FnMut() -> Result<String, String>| {
        let t = Instant::now();
        let r = f();
        let ok = r.is_ok();
        let note = r.unwrap_or_else(|e| e);
        let ms = t.elapsed().as_millis();
        println!("{} {name} ({ms} ms)\n    {}", if ok { "PASS" } else { "FAIL" }, note.replace('\n', "\n    "));
        passed.set(passed.get() && ok);
        rows.push((name, ok, ms, note.lines().next().unwrap_or("").to_string()));
        ok
    };
    let modes: Vec<String> = std::env::args().skip(1).collect();
    if mode == "alpine" {
        let _turn = turn::take(&root, "KAI-SM03").expect("撮影の順番");
        let mut cmd = Command::new(std::env::var_os("KAI_LAB_PYTHON").expect("研究用 Python"));
        cmd.env("KAI_LAB_LOCK", std::env::temp_dir().join("kai-heavy-job.lock"));
        cmd.args(["-B", "-X", "utf8", "docs/research/alpine.py"]).args(&modes[1..]).current_dir(root);
        let (ok, _) = turn::run(&mut cmd, turn::limit(20), true).expect("研究用撮影");
        if !ok {
            std::process::exit(1);
        }
        return;
    }
    let known = |m: &String| ["fast", "lint", "test", "full", "e2e", "installer"].contains(&m.as_str());
    if modes.is_empty() || (mode != "cargo" && !modes.iter().all(known)) || (mode == "cargo" && modes.len() == 1) {
        eprintln!(
            "使い方: cargo xtask fast | lint | test | full | e2e | installer (full e2e のように並べると、順番を持ったまま続ける)\n        cargo xtask cargo <引数>  cargo を 1 つだけ、順番を守って動かす"
        );
        std::process::exit(2);
    }
    let has = |m: &str| modes.iter().any(|x| x == m);
    // fast はコンパイルしないので、いつでも動かせる
    let waiting = Instant::now();
    let turn_guard = if modes.iter().all(|m| m == "fast") {
        None
    } else {
        turn::take(&root, &modes.join(" ")).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(1)
        })
    };
    if turn_guard.is_some() {
        eprintln!("検査の順番を取るまで {} ms", waiting.elapsed().as_millis());
    }
    if mode == "cargo" {
        let r = turn::run(Command::new(cargo_exe()).args(&modes[1..]), turn::limit(20), true);
        if let Err(e) = &r {
            eprintln!("{e}");
        }
        std::process::exit(i32::from(!matches!(r, Ok((true, _)))));
    }
    let full = has("full") || has("installer");
    if has("installer") {
        step("作れる状態か", &mut || installer::ready(&root));
        if !passed.get() {
            std::process::exit(1);
        }
    }
    step("Architecture Guard", &mut || guard::run(&root));
    step("Core Invariants", &mut || manifest::check(&root));
    if full || has("lint") {
        step("rustfmt", &mut || cargo(&root, &["fmt", "--all", "--check"]).map(|_| "整形済み".into()));
        step("clippy", &mut || {
            cargo(&root, &["clippy", "-q", "--workspace", "--all-targets", "--", "-D", "warnings"]).map(|_| "警告なし".into())
        });
    }
    let measure = std::env::var("KAI_TEST_TIMINGS").is_ok_and(|s| s == "1");
    let mut suite = |name, build_name, check_name, args: &[&str], layer| {
        if !measure {
            step(name, &mut || manifest::check_ran(&root, &cargo(&root, args)?, layer));
            return;
        }
        let build_ok = step(build_name, &mut || {
            let mut build = args.iter().copied().take_while(|a| *a != "--").collect::<Vec<_>>();
            build.extend(["--no-run", "--timings", "--message-format=json-render-diagnostics"]);
            cargo(&root, &build).map(|out| build_report(&out))
        });
        if !build_ok {
            return;
        }
        // ビルド結果を合格の代わりには使わない。実行と登録の照合はどちらも必須。
        let mut output = None;
        step(name, &mut || {
            let out = cargo(&root, args)?;
            let report = out.lines().filter(|l| l.starts_with("test result:")).collect::<Vec<_>>().join("\n");
            output = Some(out);
            Ok(report)
        });
        if let Some(out) = output {
            step(check_name, &mut || manifest::check_ran(&root, &out, layer));
        }
    };
    if full || has("test") {
        suite("Tests", "Test build", "Executed tests", &["test", "--workspace", "--no-fail-fast"], "auto");
    }
    if has("e2e") {
        suite(
            "E2E (Blender・GPU)",
            "E2E build",
            "Executed E2E",
            &["test", "-p", "kai-cli", "-p", "kai-app", "--no-fail-fast", "--", "--ignored"],
            "e2e",
        );
    }
    if has("installer") {
        // 1 つでも不合格なら作らない
        step("インストーラー", &mut || {
            if passed.get() { installer::build(&root) } else { Err("上の不合格を直してから作ります".into()) }
        });
    }
    let failed = rows.iter().any(|r| !r.1);
    if let Ok(p) = std::env::var("GITHUB_STEP_SUMMARY") {
        let mut s = String::from("## Kai Architecture Integrity\n\n| 層 | 結果 | ms | 内訳 |\n|---|---|---:|---|\n");
        for (n, ok, ms, note) in &rows {
            s += &format!("| {n} | {} | {ms} | {note} |\n", if *ok { "合格" } else { "**不合格**" });
        }
        s += "\nBlender・GPU・画面の実機確認は、この結果に含まれない (`cargo xtask e2e` と docs/STATUS.md)。\n";
        let _ = std::fs::write(p, s);
    }
    std::process::exit(i32::from(failed));
}

fn build_report(output: &str) -> String {
    let (mut built, mut fresh) = (0, 0);
    for line in output.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        if v["reason"] == "compiler-artifact" {
            match v["fresh"].as_bool() {
                Some(true) => fresh += 1,
                Some(false) => built += 1,
                None => {}
            }
        }
    }
    format!("Cargo の成果物　再ビルド {built}、変更なし {fresh} (詳細は target/cargo-timings)")
}

#[test]
fn build_report_counts_only_cargo_artifacts() {
    let report = build_report(
        r#"{"reason":"compiler-artifact","fresh":true}
{"reason":"compiler-artifact","fresh":false}
{"reason":"compiler-artifact","fresh":false}
{"reason":"build-script-executed","fresh":true}
{"reason":"build-finished","success":true}
    Finished test profile"#,
    );
    assert!(report.contains("再ビルド 2、変更なし 1"), "{report}");
}

fn cargo_exe() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".into())
}

fn cargo(root: &Path, args: &[&str]) -> Result<String, String> {
    // CI は毎回ほぼ最初からビルドするので、依存の最適化を省いて時間を縮める。確かめる内容は変わらない
    let fast: &[&str] = if turn::ci() { &["--config", "profile.dev.package.\"*\".opt-level=0"] } else { &[] };
    let (ok, text) = turn::run(Command::new(cargo_exe()).args(fast).args(args).current_dir(root), turn::limit(20), false)?;
    if ok {
        return Ok(text);
    }
    let lines: Vec<&str> = text.lines().filter(|l| !l.contains("... ok") && !l.trim().is_empty()).collect();
    Err(lines[lines.len().saturating_sub(60)..].join("\n"))
}
