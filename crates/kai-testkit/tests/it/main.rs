mod aero;
mod asks;
mod jobs;
mod library;
mod loft;
mod movie;
mod relay;
mod relocate;
mod review;
mod shelf;
mod solid;
mod storage;
mod tools;

use kai_core::blender::Install;
use kai_core::{Kai, Store};
use std::path::PathBuf;

pub struct Bench {
    pub dir: tempfile::TempDir,
    pub kai: Kai,
    pub store: Store,
}

/// 偽の Blender を使う、使い捨てのプロジェクト。
pub fn bench() -> Bench {
    let dir = tempfile::tempdir().unwrap();
    let fake = Install { exe: PathBuf::from(env!("CARGO_BIN_EXE_kai-fake-blender")), version: "5.3.1".into() };
    let cad = Install { exe: fake.exe.clone(), version: "0.75.0".into() };
    let kai = Kai::new(dir.path().join("ws"), "cli")
        .with_blender(Ok(fake))
        .with_solidcraft(Ok(cad))
        .with_heavy_lock(dir.path().join("heavy.lock"));
    let store = kai.create_project("試作").unwrap();
    Bench { dir, kai, store }
}
mod window;
mod world;
