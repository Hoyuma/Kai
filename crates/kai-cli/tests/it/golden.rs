//! 小さな基準の作品。形式 1 で保存した実物を、これからの版でも同じ内容で開けることを確かめる。
use kai_core::{Kai, Store};
use serde_json::{Value, json};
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

/// 数は、数学ライブラリの最後の桁の違いを許して比べる。
fn same(a: &Value, b: &Value, at: &str) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            assert!((x - y).abs() <= 1.0e-4 * y.abs().max(1.0), "{at}: {x} {y}");
        }
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{at}");
            x.iter().zip(y).enumerate().for_each(|(i, (x, y))| same(x, y, &format!("{at}[{i}]")));
        }
        (Value::Object(x), Value::Object(y)) => {
            assert_eq!(x.keys().collect::<Vec<_>>(), y.keys().collect::<Vec<_>>(), "{at}");
            x.iter().for_each(|(k, v)| same(v, &y[k], &format!("{at}.{k}")));
        }
        _ => assert_eq!(a, b, "{at}"),
    }
}

// Integrity: INV-002, INV-013, INV-014
#[test]
fn golden_project_v2_opens_the_same_world() {
    let d = tempfile::tempdir().unwrap();
    copy(&fixtures().join("project-v2"), &d.path().join("golden"));
    let kai = Kai::new(d.path().into(), "cli");
    let s = Store::open(&d.path().join("golden")).unwrap();
    let want: Value = serde_json::from_slice(&std::fs::read(fixtures().join("project-v2.expected.json")).unwrap()).unwrap();
    let id = want["world_id"].as_str().unwrap();
    same(&kai.inspect_world(&s, id).unwrap(), &want, "world");
    // 造形では新しい版を使っていて、世界は古い版のまま
    assert!(want["nodes"][0]["newer_revision_id"].is_string() && want["scatters"][0]["placed"].as_u64().unwrap() > 20);
    let g = kai.world(&s, id).unwrap().0.generation;
    kai.step_world(&s, id, Some(g), false).unwrap();
    kai.step_world(&s, id, None, true).unwrap();
    assert!(kai.export_world(&s, id, "w.glb").unwrap()["instances"].as_u64().unwrap() > 20);
}

// Integrity: INV-002, INV-022
#[test]
fn golden_project_v3_keeps_how_the_camera_moves() {
    let d = tempfile::tempdir().unwrap();
    copy(&fixtures().join("project-v3"), &d.path().join("golden"));
    let kai = Kai::new(d.path().into(), "cli");
    let want: Value = serde_json::from_slice(&std::fs::read(fixtures().join("project-v3.expected.json")).unwrap()).unwrap();
    let id = want["world_id"].as_str().unwrap();
    let ask = json!({"project": "golden", "world_id": id, "include_keyframes": true});
    same(&kai_core::tools::call(&kai, "world_inspect", ask).unwrap().value, &want, "world");
    // ほかの編集で書き直しても、滑らかな出入りは消えない
    let s = Store::open(&d.path().join("golden")).unwrap();
    let (r, before, _) = kai.world(&s, id).unwrap();
    let edit = kai_core::Edit { base_generation: Some(r.generation), ..Default::default() };
    kai.edit_world(&s, &edit, id, &[kai_core::world::WorldOp::Rename { name: "別名".into() }]).unwrap();
    let after = kai.world(&s, id).unwrap().1;
    assert_eq!((&after.cameras, &after.nodes), (&before.cameras, &before.nodes));
    assert!(after.cameras[0].keyframes.iter().any(|k| !k.ease.is_linear()));
    // 間の時刻でも、中心までの距離のずれは 0.2% まで (契約 §20)
    let far = |t| glam::Vec3::from(after.cameras[0].pose(Some(t)).translation) * glam::Vec3::new(1.0, 0.0, 1.0);
    for i in 0..=30 {
        assert!((far(i as f32 / 10.0).length() - 9.0).abs() < 9.0 * 0.002, "{i}");
    }
}

// Integrity: INV-002, INV-025
#[test]
fn golden_project_v4_replays_the_same_impact_after_undo() {
    let d = tempfile::tempdir().unwrap();
    copy(&fixtures().join("project-v4"), &d.path().join("golden"));
    let k = Kai::new(d.path().into(), "cli");
    let s = Store::open(&d.path().join("golden")).unwrap();
    let project = s.load().unwrap().project;
    assert_eq!(project.format_version, 4);
    let id = &project.worlds[0].id;
    let (at, world, warnings) = k.world(&s, id).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(world.weather.wind_m_s, [1., 0., 0.]);
    assert_eq!(world.impacts.len(), 1);
    let e = &world.impacts[0].event;
    assert_eq!((e.time_s, e.depth_m, e.seed, e.particles), (0.5, 0.025, 42, 24));
    let frame = |w: &kai_core::world::WorldState, t| k.frame(&s, w, Some(t)).unwrap();
    let original = frame(&world, 0.4);
    assert!(original.batches[0].key.starts_with("land:"));
    assert!(!original.batches.iter().any(|b| b.is_particle()));
    let after = frame(&world, 0.55);
    let ground = &after.batches[0];
    assert!(ground.key.starts_with("marked:"));
    assert_ne!(ground.model.parts[1].mesh.positions, original.batches[0].model.parts[1].mesh.positions);
    let grains = after.batches.iter().find(|b| b.is_particle()).unwrap();
    assert!(!grains.worlds.is_empty() && grains.owners.iter().all(|o| !o.is_empty()));
    let g = k.step_world(&s, id, Some(at.generation), false).unwrap();
    assert!(k.world(&s, id).unwrap().1.impacts.is_empty());
    assert_eq!(s.load().unwrap().project.format_version, 4);
    k.step_world(&s, id, Some(g), true).unwrap();
    let restored = k.world(&s, id).unwrap().1;
    assert_eq!(restored, world);
    let repeat = frame(&restored, 0.55);
    assert_eq!(repeat.batches[0].key, ground.key);
    assert_eq!(repeat.batches.iter().find(|b| b.is_particle()).unwrap().worlds, grains.worlds);
    assert_eq!(original.batches[0].model.parts[1].mesh.positions, frame(&restored, 0.4).batches[0].model.parts[1].mesh.positions);
}

// Integrity: INV-002, INV-025
#[test]
fn migrating_world_conditions_preserves_prior_versions_and_history() {
    use kai_core::world::{Weather, WorldOp};
    for version in 1..=3 {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("golden");
        copy(&fixtures().join(format!("project-v{version}")), &path);
        let kai = Kai::new(d.path().into(), "cli");
        let s = Store::open(&path).unwrap();
        let initial = s.load().unwrap();
        assert_eq!(initial.project.format_version, version);
        let id = if version == 1 {
            kai.create_world(&s, &Default::default(), "峠").unwrap().world_id
        } else {
            initial.project.worlds[0].id.clone()
        };
        let (old, original, warnings) = kai.world(&s, &id).unwrap();
        assert!(warnings.is_empty());
        let save = |g, weather| {
            kai.edit_world(&s, &kai_core::Edit { base_generation: Some(g), ..Default::default() }, &id, &[WorldOp::SetWeather(weather)])
                .unwrap()
                .generation
        };
        let g = save(old.generation, Weather::default());
        let prev = Store::open(&path).unwrap().load().unwrap();
        assert_eq!(prev.project.format_version, version.max(2));
        let before = kai.world(&s, &id).unwrap().1;
        assert_eq!((&before.nodes, &before.cameras), (&original.nodes, &original.cameras));
        let prior_file = path.join(format!("worlds/{id}/{:06}.json", before.seq));
        let bytes = std::fs::read(&prior_file).unwrap();
        let weather = Weather { wind_m_s: [2., 0., 0.], snowfall: 10, ..Default::default() };
        let g = save(g, weather);
        let reopen = || Store::open(&path).unwrap();
        let new = || {
            let snap = reopen().load().unwrap();
            assert_eq!(snap.project.format_version, 4);
            assert_eq!(snap.project.head, initial.project.head);
            let (_, state, warnings) = kai.world(&reopen(), &id).unwrap();
            assert!(warnings.is_empty());
            state
        };
        let after = new();
        assert_eq!(after.weather, weather);
        assert_eq!((&after.nodes, &after.cameras), (&original.nodes, &original.cameras));
        let g = kai.step_world(&reopen(), &id, Some(g), false).unwrap();
        assert_eq!(new(), before);
        kai.step_world(&reopen(), &id, Some(g), true).unwrap();
        assert_eq!(new(), after);
        assert_eq!(std::fs::read(prior_file).unwrap(), bytes);
    }
}
