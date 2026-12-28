//! プロジェクトの外を触らせないためのパスの検査 (INV-006)。

use crate::{KaiError, Result};
use std::path::{Component, Path, PathBuf};

/// `root` の中を指す相対パスだけを実際のパスに直す。
/// `..`・絶対パス・ドライブ・代替データストリーム・予約名を断り、途中のリンクとジャンクションもたどらない。
pub fn resolve(root: &Path, rel: &str) -> Result<PathBuf> {
    if rel.is_empty() || rel.len() > 1024 {
        return Err(KaiError::denied("パスが空か、長すぎます"));
    }
    let normalized = rel.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(KaiError::denied("作品の中の相対パスで指定してください"));
    }
    let mut out = root.to_path_buf();
    for seg in normalized.split('/') {
        check_segment(seg)?;
        out.push(seg);
        if let Ok(meta) = std::fs::symlink_metadata(&out)
            && is_link(&meta)
        {
            return Err(KaiError::denied("リンクやジャンクションの先は扱いません"));
        }
    }
    // 念のため、実在する最も深い親が本当に root の中かを確かめる
    let real_root = root.canonicalize()?;
    // 記録を差し替えている一瞬は、消えた方のファイルの場所が返ることがある。中にあると確かめられるまで、短くやり直す
    let mut tries = 0;
    loop {
        match inside(&out, &real_root) {
            Err(_) if tries < 10 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            r => return r.map(|()| out),
        }
    }
}

fn inside(path: &Path, real_root: &Path) -> Result<()> {
    let mut probe = path;
    while !probe.exists() {
        probe = probe.parent().ok_or_else(|| KaiError::denied("パスを確認できません"))?;
    }
    if probe.canonicalize()?.starts_with(real_root) { Ok(()) } else { Err(KaiError::denied("作品の外は扱いません")) }
}

pub fn is_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // クラウド同期の置き場所も再解析ポイントになり得るので、名前を別の場所へ向けるものだけを断る
        meta.file_type().is_symlink() || (meta.is_dir() && meta.file_attributes() & 0x400 != 0)
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn check_segment(seg: &str) -> Result<()> {
    let bad = seg.is_empty()
        || seg == "."
        || seg == ".."
        || seg.ends_with(['.', ' '])
        || seg.chars().any(|c| c.is_control() || "<>:\"|?*".contains(c))
        || Path::new(seg).components().any(|c| !matches!(c, Component::Normal(_)));
    let stem = seg.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = |p: &str| stem.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && n != "0");
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT");
    if bad || reserved {
        return Err(KaiError::denied(format!("使えない名前が含まれています: {}", seg.escape_debug())));
    }
    Ok(())
}

/// プロジェクトや書き出しの名前として安全か。
pub fn check_name(name: &str) -> Result<()> {
    if name.trim() != name || name.chars().count() > 80 || name.contains(['/', '\\']) || name.starts_with('.') {
        return Err(KaiError::invalid("名前は 80 文字以内で、前後の空白・区切り文字・先頭のピリオドを使わずに指定してください"));
    }
    check_segment(name).map_err(|e| KaiError::invalid(e.message))
}
