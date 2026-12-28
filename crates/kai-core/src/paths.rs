//! プロジェクトの外を触らせないためのパスの検査 (INV-006)。

use crate::{KaiError, Result};
use std::path::{Component, Path, PathBuf};

/// `root` の中を指す相対パスだけを実際のパスに直す。
/// `..`・絶対パス・ドライブ・代替データストリーム・予約名を断り、途中のリンクとジャンクションもたどらない。
pub fn resolve(root: &Path, rel: &str) -> Result<PathBuf> {
    resolve_with(root, rel, inside)
}

fn resolve_with(root: &Path, rel: &str, mut verify: impl FnMut(&Path, &Path) -> Result<()>) -> Result<PathBuf> {
    if rel.is_empty() || rel.len() > 1024 {
        return Err(KaiError::denied("パスが空か、長すぎます"));
    }
    let normalized = rel.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(KaiError::denied("作品の中の相対パスで指定してください"));
    }
    let out = checked_path(root, &normalized)?;
    let real_root = root.canonicalize()?;
    // 保存中に旧ハンドルが削除待ち領域を指すことがある (ADR 0033)。
    // 通常は書き手と競合しない。所在が不確かな記録だけ、名前を固定して全経路を確かめ直す。
    let result = verify(&out, &real_root);
    #[cfg(windows)]
    if result.is_err() && out.extension().is_some_and(|ext| ext == "json" || ext == "bak") {
        let parent = out.parent().ok_or_else(|| KaiError::denied("親を確認できません"))?;
        inside(parent, &real_root)?;
        let _pin = pin_record(&out)?;
        checked_path(root, &normalized)?;
        verify(&out, &real_root)?;
        return Ok(out);
    }
    result.map(|()| out)
}

fn checked_path(root: &Path, normalized: &str) -> Result<PathBuf> {
    let mut out = root.to_path_buf();
    for seg in normalized.split('/') {
        check_segment(seg)?;
        out.push(seg);
        match out.symlink_metadata() {
            Ok(meta) if is_link(&meta) => return Err(KaiError::denied("リンクやジャンクションの先は扱いません")),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(windows)]
fn pin_record(path: &Path) -> Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE};
    let file = std::fs::File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || is_link(&meta) {
        return Err(KaiError::denied("通常の記録だけを扱えます"));
    }
    Ok(file)
}

fn inside(path: &Path, real_root: &Path) -> Result<()> {
    let mut probe = path;
    while !probe.try_exists()? {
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

// Integrity: INV-006
#[cfg(windows)]
#[test]
fn pinned_record_cannot_move_until_its_location_is_checked() {
    let root = std::env::temp_dir().join(crate::store::new_id("kai_pin"));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("job.json");
    let tmp = root.join("swap.tmp");
    std::fs::write(&path, b"before").unwrap();
    std::fs::write(&tmp, b"after").unwrap();
    let mut calls = 0;
    let resolved = resolve_with(&root, "job.json", |p, real| {
        calls += 1;
        if calls == 1 {
            // 差し替え後の古いハンドルが作品外を指した時点を再現する。
            return Err(KaiError::denied("作品の外は扱いません"));
        }
        assert_eq!(std::fs::rename(&tmp, p).unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
        inside(p, real)
    })
    .unwrap();
    assert_eq!((calls, &resolved), (2, &path));
    assert_eq!(std::fs::read(&path).unwrap(), b"before");
    let rejected = resolve_with(&root, "job.json", |_, real| inside(root.parent().unwrap(), real));
    assert_eq!(rejected.unwrap_err().code, "path_denied");
    std::fs::rename(&tmp, &path).unwrap();
    assert_eq!(std::fs::read(resolve(&root, "job.json").unwrap()).unwrap(), b"after");
    std::fs::remove_dir_all(root).unwrap();
}
