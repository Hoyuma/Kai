//! 一覧・表紙・見本・画面の設定 (ADR 0020)。
use kai_core::library::Settings;
use kai_core::service::{About, PreviewRequest};
use kai_core::world::{WorldImage, WorldRequest};
use kai_core::{Edit, Kai, PreviewRenderer, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// 描いた回数を数え、毎回違う絵を返す。
#[derive(Default)]
struct Counter(AtomicUsize);
impl Counter {
    fn next(&self) -> Vec<u8> {
        format!("絵 {}", self.0.fetch_add(1, Ordering::SeqCst)).into_bytes()
    }
}
impl PreviewRenderer for Counter {
    fn render(&self, _: &PreviewRequest) -> Result<Vec<u8>> {
        Ok(self.next())
    }
    fn render_world(&self, _: &WorldRequest) -> Result<WorldImage> {
        Ok(WorldImage { png: self.next(), linear: None, stats: Default::default(), problems: vec![] })
    }
    fn shader(&self) -> &'static str {
        ""
    }
}

fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() { stack.push(e.path()) } else { drop(out.insert(e.path(), std::fs::read(e.path()).unwrap())) }
        }
    }
    out
}

fn add_box(kai: &Kai, store: &kai_core::Store) {
    use kai_core::geom::{Primitive, Transform};
    let recipe = kai_core::model::Recipe { primitive: Primitive::Box { size: [1.0; 3] }, material: Default::default() };
    kai.create_primitive(store, &Edit::default(), "箱", recipe, Transform::default(), About::note("")).unwrap();
}

// Integrity: INV-017
#[test]
fn looking_at_works_never_changes_them() {
    let d = tempfile::tempdir().unwrap();
    let drawn = Arc::new(Counter::default());
    let kai = Kai::new(d.path().join("ws"), "ui").with_renderer(drawn.clone());
    let (plain, sample, empty) = (kai.create_project("箱").unwrap(), kai.create_sample("見本").unwrap(), kai.create_project("空").unwrap());
    add_box(&kai, &plain);
    let works = [&plain, &sample, &empty];
    let before = works.map(|s| tree(s.root()));

    let look = || works.map(|s| kai.work_cover(s).unwrap());
    let first = look();
    assert!(first[0].is_some() && first[1].is_some() && first[2].is_none(), "何も無ければ表紙も無い");
    assert_eq!(look(), first, "中身が同じ間は描き直さない");
    assert_eq!(drawn.0.load(Ordering::SeqCst), 2);
    kai.save_settings(&Settings { scale: 1.2, ..Default::default() }).unwrap();
    assert_eq!(kai.settings().0.scale, 1.2);
    let list = kai.list_projects().unwrap();
    assert_eq!(list.len(), 3, "表紙と設定は、作品として並ばない");
    let s = list.iter().find(|p| p["project"] == "見本").unwrap();
    assert_eq!((s["models"].as_u64(), s["worlds"].as_u64()), (Some(11), Some(1)));
    assert_eq!(works.map(|s| tree(s.root())), before);

    // 直したら描き直し、古い表紙は残さない
    add_box(&kai, &plain);
    assert_ne!(kai.work_cover(&plain).unwrap(), first[0]);
    assert_eq!(std::fs::read_dir(d.path().join("ws/.covers")).unwrap().count(), 2);
}

#[test]
fn settings_that_cannot_be_read_fall_back_and_say_so() {
    let d = tempfile::tempdir().unwrap();
    let kai = Kai::new(d.path().into(), "ui");
    assert_eq!(kai.settings(), (Settings::default(), None));
    std::fs::write(d.path().join(".settings.json"), "{壊れた").unwrap();
    let (s, why) = kai.settings();
    assert!(s == Settings::default() && why.is_some());
    std::fs::write(d.path().join(".settings.json"), r#"{"format": "kai.settings", "scale": 99, "later": 1}"#).unwrap();
    assert_eq!(kai.settings().0.scale, 1.6);

    // 開けない作品も、理由を付けて最後に並べる
    std::fs::create_dir(d.path().join("壊れた作品")).unwrap();
    std::fs::write(d.path().join("壊れた作品/project.json"), "{").unwrap();
    kai.create_project("無事").unwrap();
    let l = kai.list_works(&Settings::default()).unwrap();
    assert_eq!((l[0]["project"].as_str(), l[1]["project"].as_str()), (Some("無事"), Some("壊れた作品")));
    assert!(l[0]["error"].is_null() && l[1]["error"]["message"].is_string());

    // 置き場の外の作品だけを、新しい順に覚える
    let outside = Kai::new(d.path().join("外"), "ui").create_project("遠く").unwrap();
    let inside = kai.create_project("近く").unwrap();
    let mut s = Settings::default();
    kai.remember(&mut s, &outside);
    kai.remember(&mut s, &inside);
    kai.remember(&mut s, &outside);
    assert_eq!(s.recent, [outside.root()]);
    assert_eq!((kai.free_name("近く"), kai.free_name("新しい")), ("近く 2".into(), "新しい".into()));
}
