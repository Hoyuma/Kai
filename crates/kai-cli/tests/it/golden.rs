//! 小さな基準の作品。形式 1 で保存した実物を、これからの版でも同じ内容で開けることを確かめる。
use kai_core::{Kai, Store};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

pub fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let t = to.join(e.file_name());
        if e.path().is_dir() { copy(&e.path(), &t) } else { assert!(std::fs::copy(e.path(), t).is_ok()) }
    }
}

// Integrity: INV-002, INV-005
#[test]
fn golden_project_v1_opens_with_the_same_content() {
    let d = tempfile::tempdir().unwrap();
    copy(&fixtures().join("project-v1"), &d.path().join("golden"));
    let kai = Kai::new(d.path().into(), "cli");
    let s = Store::open(&d.path().join("golden")).unwrap();
    let want: Value = serde_json::from_slice(&std::fs::read(fixtures().join("project-v1.expected.json")).unwrap()).unwrap();
    let got = kai.inspect_scene(&s).unwrap();
    assert_eq!(got["warnings"], serde_json::json!([]));
    let (g, w) = (got["nodes"].as_array().unwrap(), want["nodes"].as_array().unwrap());
    assert_eq!(g.len(), w.len());
    for (g, w) in g.iter().zip(w) {
        for k in ["name", "parent", "asset_id", "visible", "keyframes", "material_override"] {
            assert_eq!(g[k], w[k], "{k}");
        }
        for k in ["number", "note", "engine", "prompt", "triangles", "materials", "verification"] {
            assert_eq!(g["revision"][k], w["revision"][k], "{k}");
        }
        for i in 0..3 {
            assert!((g["world_size"][i].as_f64().unwrap() - w["world_size"][i].as_f64().unwrap()).abs() < 1e-5, "{g}");
        }
        let id = g["revision"]["revision_id"].as_str().unwrap();
        assert_eq!(kai.inspect_revision(&s, id).unwrap()["matches_record"], true);
        assert_eq!(s.revisions(g["asset_id"].as_str().unwrap()).unwrap().len(), w["revision"]["number"].as_u64().unwrap() as usize);
    }
    // 開いたあとも編集・書き出しができる
    assert_eq!(kai.export_scene(&s, "g.glb").unwrap()["checks"][0]["status"], "pass");
    kai.undo(&s, None).unwrap();
}
