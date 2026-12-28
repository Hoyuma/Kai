//! 品質ゲート (ADR 0006)。
//!   cargo xtask fast   Guard と不変条件の追跡だけ。作業中に何度でも
//!   cargo xtask full   fast + lint + test (PR の前に)
//!   cargo xtask lint   整形と clippy
//!   cargo xtask test   全テストと、登録したテストが本当に走ったかの確認
//!   cargo xtask e2e    実物の Blender と GPU を使うテスト (この PC でだけ)
//!   cargo xtask installer  full に合格したものから、インストーラーを作る (ADR 0018)

mod guard;
mod installer;
mod manifest;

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
    if !["fast", "lint", "test", "full", "e2e", "installer"].contains(&mode.as_str()) {
        eprintln!("使い方: cargo xtask fast | lint | test | full | e2e | installer");
        std::process::exit(2);
    }
    let full = mode == "full" || mode == "installer";
    if mode == "installer" {
        step("作れる状態か", &mut || installer::ready(&root));
        if !passed.get() {
            std::process::exit(1);
        }
    }
    step("Architecture Guard", &mut || guard::run(&root));
    step("Core Invariants", &mut || manifest::check(&root));
    if full || mode == "lint" {
        step("rustfmt", &mut || cargo(&root, &["fmt", "--all", "--check"]).map(|_| "整形済み".into()));
        step("clippy", &mut || {
            cargo(&root, &["clippy", "-q", "--workspace", "--all-targets", "--", "-D", "warnings"]).map(|_| "警告なし".into())
        });
    }
    if full || mode == "test" {
        step("Tests", &mut || {
            let out = cargo(&root, &["test", "--workspace", "--no-fail-fast"])?;
            manifest::check_ran(&root, &out, "auto")
        });
    }
    if mode == "e2e" {
        step("E2E (Blender・GPU)", &mut || {
            let out = cargo(&root, &["test", "-p", "kai-cli", "-p", "kai-app", "--no-fail-fast", "--", "--ignored"])?;
            manifest::check_ran(&root, &out, "e2e")
        });
    }
    if mode == "installer" {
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

fn cargo(root: &Path, args: &[&str]) -> Result<String, String> {
    let exe = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    // CI は毎回ほぼ最初からビルドするので、依存の最適化を省いて時間を縮める。確かめる内容は変わらない
    let fast: &[&str] = if std::env::var_os("CI").is_some() { &["--config", "profile.dev.package.\"*\".opt-level=0"] } else { &[] };
    let o = Command::new(exe).args(fast).args(args).current_dir(root).output().map_err(|e| e.to_string())?;
    let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    if o.status.success() {
        return Ok(text);
    }
    let lines: Vec<&str> = text.lines().filter(|l| !l.contains("... ok") && !l.trim().is_empty()).collect();
    Err(lines[lines.len().saturating_sub(60)..].join("\n"))
}
