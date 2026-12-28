//! インストーラーを作る (ADR 0018)。道具が無ければ理由を出して止まり、勝手には入れない。

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(c: &mut Command) -> Result<String, String> {
    let name = c.get_program().to_string_lossy().into_owned();
    let o = c.output().map_err(|e| format!("{name} を起動できません: {e}"))?;
    let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    if o.status.success() { Ok(text) } else { Err(text) }
}

fn compiler() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("KAI_ISCC") {
        return Ok(p.into());
    }
    [("ProgramFiles(x86)", "Inno Setup 6"), ("LOCALAPPDATA", "Programs\\Inno Setup 6")]
        .iter()
        .filter_map(|(var, dir)| Some(PathBuf::from(std::env::var_os(var)?).join(dir).join("ISCC.exe")))
        .find(|p| p.is_file())
        .ok_or_else(|| "Inno Setup 6 が見つかりません。入れるか、環境変数 KAI_ISCC に ISCC.exe の場所を指定してください".into())
}

fn output(root: &Path) -> PathBuf {
    root.join("target/installer").join(format!("kai-setup-{}.exe", env!("CARGO_PKG_VERSION")))
}

/// 時間のかかる検査の前に、作れる状態かを確かめる。中身と版の対応が崩れるものは作らない。
pub fn ready(root: &Path) -> Result<String, String> {
    let changes = run(Command::new("git").args(["status", "--porcelain"]).current_dir(root))?;
    if !changes.trim().is_empty() {
        return Err(format!(
            "コミットしていない変更があります。どの中身から作ったか分からなくなるので、先にコミットしてください\n{changes}"
        ));
    }
    let out = output(root);
    if out.exists() {
        return Err(format!("{} は、もうあります。Cargo.toml の版を上げてください", out.display()));
    }
    Ok(format!("版 {}、{}", env!("CARGO_PKG_VERSION"), compiler()?.display()))
}

pub fn build(root: &Path) -> Result<String, String> {
    let commit = run(Command::new("git").args(["rev-parse", "--short", "HEAD"]).current_dir(root))?;
    // 今使っている target/release の界は動いていることがあるので、触らない
    let target = root.join("target/installer-build");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    run(Command::new(cargo)
        .args(["build", "--release", "--locked", "-p", "kai-app", "-p", "kai-cli", "--target-dir"])
        .arg(&target)
        .env("KAI_BUILD", commit.trim())
        .current_dir(root))?;
    let out = output(root);
    run(Command::new(compiler()?)
        .arg("/Qp")
        .arg(format!("/DAppVersion={}", env!("CARGO_PKG_VERSION")))
        .arg(format!("/DBin={}", target.join("release").display()))
        .arg(format!("/DIcon={}", root.join("crates/kai-app/assets/icon.ico").display()))
        .arg(format!("/O{}", out.parent().expect("parent").display()))
        .arg(format!("/F{}", out.file_stem().expect("name").to_string_lossy()))
        .arg(root.join("installer/kai.iss")))?;
    let bytes = std::fs::read(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let sha: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("{} ({:.1} MB)\nSHA-256 {sha}\nコミット {}", out.display(), bytes.len() as f64 / 1e6, commit.trim()))
}

#[cfg(test)]
mod tests {
    // Integrity: INV-016
    #[test]
    fn the_script_never_deletes_works_or_stops_programs() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
        let s = std::fs::read_to_string(root.join("installer/kai.iss")).unwrap();
        let works: Vec<&str> = s.lines().filter(|l| l.contains("Kai\\Works") && !l.contains("MsgBox")).collect();
        assert_eq!(works, ["Name: \"{localappdata}\\Kai\\Works\"; Flags: uninsneveruninstall"]);
        for bad in ["taskkill", "TerminateProcess", "DelTree", "filesandordirs", "CloseApplications=yes", "CloseApplications=force"] {
            assert!(!s.contains(bad), "{bad}");
        }
        assert!(s.contains("PrivilegesRequired=lowest"));
    }
}
