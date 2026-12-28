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

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("workspace").to_path_buf();
    let mode = std::env::args().nth(1).unwrap_or_default();
    let mut rows: Vec<(&str, bool, String)> = Vec::new();
    let passed = std::cell::Cell::new(true);
    let mut step = |name: &'static str, f: &mut dyn FnMut() -> Result<String, String>| {
        let t = Instant::now();
        let r = f();
        let ok = r.is_ok();
        let note = r.unwrap_or_else(|e| e);
        println!("{} {name} ({} ms)\n    {}", if ok { "PASS" } else { "FAIL" }, t.elapsed().as_millis(), note.replace('\n', "\n    "));
        passed.set(passed.get() && ok);
        rows.push((name, ok, note.lines().next().unwrap_or("").into()));
    };
    let modes: Vec<String> = std::env::args().skip(1).collect();
    let known = |m: &String| ["fast", "lint", "test", "full", "e2e", "installer"].contains(&m.as_str());
    if modes.is_empty() || (mode != "cargo" && !modes.iter().all(known)) || (mode == "cargo" && modes.len() == 1) {
        eprintln!(
            "使い方: cargo xtask fast | lint | test | full | e2e | installer (full e2e のように並べると、順番を持ったまま続ける)\n        cargo xtask cargo <引数>  cargo を 1 つだけ、順番を守って動かす"
        );
        std::process::exit(2);
    }
    let has = |m: &str| modes.iter().any(|x| x == m);
    // fast はコンパイルしないので、いつでも動かせる
    let _turn = if modes.iter().all(|m| m == "fast") {
        None
    } else {
        turn::take(&root, &modes.join(" ")).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(1)
        })
    };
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
    if full || has("test") {
        step("Tests", &mut || {
            let out = cargo(&root, &["test", "--workspace", "--no-fail-fast"])?;
            manifest::check_ran(&root, &out, "auto")
        });
    }
    if has("e2e") {
        step("E2E (Blender・GPU)", &mut || {
            let out = cargo(&root, &["test", "-p", "kai-cli", "-p", "kai-app", "--no-fail-fast", "--", "--ignored"])?;
            manifest::check_ran(&root, &out, "e2e")
        });
    }
    if has("installer") {
        // 1 つでも不合格なら作らない
        step("インストーラー", &mut || {
            if passed.get() { installer::build(&root) } else { Err("上の不合格を直してから作ります".into()) }
        });
    }
    let failed = rows.iter().any(|r| !r.1);
    if let Ok(p) = std::env::var("GITHUB_STEP_SUMMARY") {
        let mut s = String::from("## Kai Architecture Integrity\n\n| 層 | 結果 | |\n|---|---|---|\n");
        for (n, ok, note) in &rows {
            s += &format!("| {n} | {} | {note} |\n", if *ok { "合格" } else { "**不合格**" });
        }
        s += "\nBlender・GPU・画面の実機確認は、この結果に含まれない (`cargo xtask e2e` と docs/STATUS.md)。\n";
        let _ = std::fs::write(p, s);
    }
    std::process::exit(i32::from(failed));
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
