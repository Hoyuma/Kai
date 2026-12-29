//! KAI-SM03 の二つの専用撮影器で同じ時刻を評価する。通常の v2 には追加しない。
use glam::{Mat4, Vec3};
use kai_core::geom::impact::{self, Impact, Preset};
use kai_core::model::Node;
use kai_core::world::{ShotCamera, Weather};
use kai_core::{movie, service, store};
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;

fn pose(m: Mat4) -> Value {
    let (scale, q, xyz) = m.to_scale_rotation_translation();
    assert!(scale.abs_diff_eq(Vec3::ONE, 1e-5));
    json!([xyz.to_array(), q.to_array()])
}

fn main() {
    let path = PathBuf::from(std::env::args_os().nth(1).expect("manifest.json"));
    let bytes = std::fs::read(&path).unwrap();
    let transfer = store::sha256(&bytes);
    let m: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(m["format"], "kai.unreal.v2");
    assert_eq!(m["time"], 1.5);
    assert_eq!(m["glb_sha256"], store::sha256_file(&path.with_file_name("scene.glb")).unwrap().0);
    let nodes: Vec<Node> = serde_json::from_value(m["nodes"].clone()).unwrap();
    let cameras: Vec<ShotCamera> = serde_json::from_value(m["cameras"].clone()).unwrap();
    let effects = &m["effects"];
    let w: Weather = serde_json::from_value(effects["weather"].clone()).unwrap();
    assert_eq!(effects["impacts"].as_array().unwrap().len(), 1);
    let strike = &effects["impacts"][0];
    let mut event: Impact = serde_json::from_value(strike["event"].clone()).unwrap();
    event.check().unwrap();
    assert_eq!(event.preset, Preset::Powder);
    assert_eq!(event.point_m, [0.; 3]);
    assert_eq!(event.time_s, 1.25);
    assert_eq!(m["terrain"]["relief"]["kind"], "slope");
    assert_eq!(nodes.iter().filter(|n| !n.keyframes.is_empty()).count(), 1);
    let axe = nodes.iter().find(|n| !n.keyframes.is_empty()).unwrap();
    assert_eq!(strike["input"]["node_id"], axe.id);
    assert_eq!(strike["revision_id"], axe.revision.as_ref().unwrap().as_str());
    event.wind_m_s = (Vec3::from(event.wind_m_s) + Vec3::from(w.wind_m_s)).into();
    let mut frames = Vec::new();
    for i in 0..120 {
        let t = movie::time_of(0., 24, i);
        let views: Vec<_> = cameras.iter().map(|c| pose(c.pose(Some(t)).matrix())).collect();
        let tool = pose(service::world_matrix(&nodes, &axe.id, Some(t)));
        let snow = w.snowfall_at(t, event.normal.into());
        let powder = impact::launched(&event, t, w.gravity_m_s2).map(|(id, m)| (w.snowfall + id, m));
        let grains: Vec<_> = snow
            .chain(powder)
            .map(|(id, m)| {
                let at = m.w_axis.truncate();
                let radius = m.x_axis.x;
                json!([id, at.to_array(), radius])
            })
            .collect();
        frames.push(json!({"t":t, "marked":t>=event.time_s, "cameras":views, "axe":tool, "grains":grains}));
    }
    // 新規書き出しと、同じ評価器で全コマを再計算する追試の両方で内容を固定する。
    let path = PathBuf::from(std::env::args_os().nth(2).expect("output.json"));
    assert_eq!(path.extension().unwrap(), "json");
    let bytes = serde_json::to_vec(&json!({"transfer":transfer,"fps":24,"frames":frames})).unwrap();
    if std::env::args_os().nth(3).as_deref() == Some(std::ffi::OsStr::new("--verify")) {
        assert!(std::fs::read(&path).unwrap() == bytes, "Motion changed");
    } else {
        std::fs::File::create_new(&path).unwrap().write_all(&bytes).unwrap();
    }
    let proof = path.with_extension("sha256");
    let digest = store::sha256(&bytes);
    if proof.exists() {
        assert_eq!(std::fs::read_to_string(proof).unwrap(), digest);
    } else {
        std::fs::File::create_new(proof).unwrap().write_all(digest.as_bytes()).unwrap();
    }
    println!("{digest}");
}
