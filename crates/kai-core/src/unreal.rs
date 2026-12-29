//! UE とのファイル交換 (ADR 0035)。Editor の起動や作品内のスクリプト実行は行わない。

use crate::model::{HeadRef, WorldRef};
use crate::service::visible_nodes;
use crate::store::{new_id, sha256, sha256_file};
use crate::world::{Frame, WorldState};
use crate::{Kai, KaiError, Result, Store};
use glam::Vec3;
use kai_geom::{Transform, glb, measure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs;
use std::io::Read;

mod sample;
mod sequence;
pub use sequence::Shot;

const MANIFEST: usize = 32 << 20;
// kai_import.py の MAX_ACTORS / MAX_REPORT_BYTES。配置 5 千・散布 5 万・地形・カメラの
// 各行に、識別子と倍精度の位置・寸法 6 値を含めて 256 バイトを見込む。
const MAX_ACTORS: usize = 60_000;
const REPORT: usize = 16 << 20;
const _: () = assert!(MAX_ACTORS * 256 + 64 * 2048 + 512 <= REPORT);

fn snapshot(store: &Store, id: &str) -> Result<(String, WorldRef, WorldState)> {
    let snap = store.load()?;
    let (at, state, warnings) = store.load_world(&snap.project, id)?;
    if !snap.warnings.is_empty() || !warnings.is_empty() {
        return Err(KaiError::corrupt("復旧した版です。元の作品を確認してから書き出してください"));
    }
    Ok((snap.project.id, at, state))
}

#[derive(Serialize, Deserialize)]
struct Target {
    label: String,
    owner: String,
    instance: usize,
    origin_cm: [f32; 3],
    size_cm: Option<[f32; 3]>,
}

// 界のカメラ正面 -Z を UE の +X としたときの照合目標。GLB 自体は変換しない。
fn expected(p: [f32; 3]) -> [f32; 3] {
    [-p[2] * 100.0, p[0] * 100.0, p[1] * 100.0]
}

fn actor_bounds(model: &kai_geom::Model) -> Result<measure::Bounds> {
    // UE の Static Mesh は未使用の頂点を外形に含めない (ADR 0048)。
    let invalid = || KaiError::invalid("面の外形を計測できません");
    let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
    for part in &model.parts {
        let mesh = &part.mesh;
        if !mesh.indices.len().is_multiple_of(3) {
            return Err(invalid());
        }
        for &i in &mesh.indices {
            let p = Vec3::from(*mesh.positions.get(i as usize).ok_or_else(invalid)?);
            if !p.is_finite() {
                return Err(invalid());
            }
            min = min.min(p);
            max = max.max(p);
        }
    }
    if min.x > max.x {
        return Err(invalid());
    }
    Ok(measure::Bounds { min: min.to_array(), max: max.to_array() })
}

fn targets(frame: &Frame, cameras: &[glb::ExportCamera]) -> Result<Vec<Target>> {
    if frame.instances + cameras.len() > MAX_ACTORS {
        return Err(KaiError::new("limit_exceeded", "Unreal の測定対象が 60,000 件を超えます。世界を分けてください"));
    }
    let mut out = Vec::with_capacity(frame.instances + cameras.len());
    for b in &frame.batches {
        // UE の Actor Bounds との比較用。共有するメッシュの頂点は一度だけ調べる。
        let base = actor_bounds(&b.model)?;
        for (i, (m, owner)) in b.worlds.iter().zip(&b.owners).enumerate() {
            let (lo, hi) = base.corners().into_iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| {
                let v = m.transform_point3(p);
                (lo.min(v), hi.max(v))
            });
            out.push(Target {
                label: format!("KaiMesh{:06}", out.len()),
                owner: owner.clone(),
                instance: i,
                origin_cm: expected(m.w_axis.truncate().to_array()),
                size_cm: Some(expected((hi - lo).to_array()).map(f32::abs)),
            });
        }
    }
    for c in cameras {
        out.push(Target {
            label: c.name.clone(),
            owner: String::new(),
            instance: 0,
            origin_cm: expected(c.transform.translation),
            size_cm: None,
        });
    }
    Ok(out)
}

#[derive(Deserialize)]
struct Source {
    format: String,
    effects: Option<sample::Sample>,
    project_id: String,
    world_id: String,
    head: HeadRef,
    generation: u64,
    glb_sha256: String,
    actors: Vec<Target>,
    #[serde(default)]
    camera_targets: Vec<CameraTarget>,
}

#[derive(Serialize, Deserialize)]
struct CameraTarget {
    index: usize,
    forward: [f32; 3],
    up: [f32; 3],
    sensor_height_mm: f32,
    focal_length_mm: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    format: String,
    transfer_id: String,
    glb_sha256: String,
    actors: Vec<Observation>,
    probe_cm: Option<[f32; 3]>,
    preview_cut: Option<bool>,
    #[serde(default)]
    cameras: Vec<CameraPair>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CameraPair {
    index: usize,
    label: String,
    import: Option<CameraReading>,
    cine: CameraReading,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CameraReading {
    origin_cm: [f32; 3],
    forward: [f32; 3],
    up: [f32; 3],
    vfov_deg: f32,
    hfov_deg: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    index: usize,
    label: String,
    origin_cm: [f32; 3],
    size_cm: Option<[f32; 3]>,
}

fn bounded_read(store: &Store, name: &str, limit: usize) -> Result<Vec<u8>> {
    let path = store.path(name)?;
    if !path.is_file() {
        return Err(KaiError::not_found(format!("{name} がありません")));
    }
    let mut data = Vec::new();
    fs::File::open(path)?.take((limit + 1) as u64).read_to_end(&mut data)?;
    if data.len() > limit {
        return Err(KaiError::new("limit_exceeded", "Unreal の照合用ファイルが大きすぎます"));
    }
    Ok(data)
}

impl Kai {
    /// 作品とは別に、書き出しごとに新しいフォルダーを作る。
    pub fn export_unreal(&self, store: &Store, id: &str, generation: u64, time: Option<f32>) -> Result<Value> {
        self.export_shot(store, id, generation, time, None)
    }

    pub fn export_shot(&self, store: &Store, id: &str, generation: u64, time: Option<f32>, shot: Option<&Shot>) -> Result<Value> {
        if time.is_some() && shot.is_some() {
            return Err(KaiError::invalid("time と sequence は同時に指定できません"));
        }
        if let Some(p) = shot {
            crate::movie::frame_count(p.start, p.end, p.fps)?;
        }
        let time = time.or_else(|| shot.map(|p| p.start));
        if time.is_some_and(|v| !(0.0..=86400.0).contains(&v)) {
            return Err(KaiError::invalid("時刻は 0〜86400 秒です"));
        }
        let (project_id, at, mut state) = snapshot(store, id)?;
        if generation != at.generation {
            return Err(KaiError::conflict("世界が変わりました。再読込してから書き出してください"));
        }
        let dynamic = state.has_dynamic_effects();
        if dynamic && (shot.is_some() || time.is_none()) {
            return Err(KaiError::new("unsupported", "動的効果は再生時刻を指定した静止画だけを Unreal に渡せます"));
        }
        let shown: HashSet<String> = visible_nodes(&state.nodes).into_iter().map(str::to_owned).collect();
        state.nodes.retain(|n| shown.contains(&n.id));
        state.scatters.retain(|s| s.visible);
        state.lights.retain(|l| l.visible);
        state.usage.retain(|id, _| shown.contains(id));
        state.bodies.retain(|id, _| shown.contains(id));
        if dynamic {
            sample::validate_sources(&state)?;
        }
        for (asset, rev) in state.revisions() {
            let r = store.revision(rev)?;
            if r.id != rev || r.asset_id != asset {
                return Err(KaiError::corrupt("配置先の資産と版が一致しません"));
            }
        }
        // 別の作品や差し替え前の表示キャッシュを使わず、Store で改めて SHA-256 を照合する。
        let fresh = Kai::new(self.workspace.clone(), self.origin);
        let frame = fresh.collect_frame(store, &state, time, true)?;
        if let Some(w) = frame.warnings.first() {
            return Err(KaiError::new("incomplete", format!("書き出せない配置があります。{w}")));
        }
        let cameras: Vec<_> = state
            .cameras
            .iter()
            .enumerate()
            .map(|(i, c)| glb::ExportCamera {
                name: format!("KaiCamera{i:06}"),
                transform: Transform { scale: [1.0; 3], ..c.pose(time) },
                yfov: c.yfov(),
                znear: c.near_m,
            })
            .collect();
        let mut actors = targets(&frame, &cameras)?;
        let mut camera_targets = Vec::new();
        for (i, (target, c)) in actors[frame.instances..].iter_mut().zip(&state.cameras).enumerate() {
            target.owner = c.id.clone();
            let direction = |axis: Vec3| {
                let p: Vec3 = cameras[i].transform.quat() * axis;
                [-p.z, p.x, p.y]
            };
            camera_targets.push(CameraTarget {
                index: frame.instances + i,
                forward: direction(Vec3::NEG_Z),
                up: direction(Vec3::Y),
                sensor_height_mm: c.sensor_height_mm,
                focal_length_mm: c.focal_length_mm,
            });
        }
        if shot.is_some() || dynamic {
            for batch in &frame.batches {
                for m in &batch.worlds {
                    sequence::pose(*m, false)?;
                }
            }
        }
        let sequence = shot.map(|p| p.bake(&state, &actors)).transpose()?;
        let frame_count = sequence.as_ref().map_or(0, |v| v.frames);
        let mut labels = actors.iter();
        let (bytes, mut warnings) = self.world_glb_named(&frame, &cameras, |_, _| labels.next().expect("配置の順").label.clone())?;
        if bytes.len() > glb::MAX_BYTES {
            return Err(KaiError::new("limit_exceeded", "GLB が 512 MiB を超えます。世界を分けてください"));
        }
        if actors.len() > glb::MAX_NODES {
            warnings.push("この GLB は界で読み戻せる配置数を超えています".into());
        }
        for b in &frame.batches {
            warnings.extend(b.model.warnings.iter().map(|s| format!("{}　{s}", b.name)));
        }
        warnings.push("GLB は指定姿勢の静止画用。親子関係・キー・光・空・露出・霞は台帳のみ。HDRI と骨格の元データは含みません".into());
        warnings.push("GLB の発光色は最大 1。材質とカメラの再現、軸と寸法は Unreal 上で検証が必要です".into());
        if !dynamic && state.has_conditions() {
            warnings.push("世界条件・用途・過去の並進記録は台帳のみです".into());
        }
        let digest = sha256(&bytes);
        let effects = if dynamic {
            let t = time.ok_or_else(|| KaiError::invalid("再生時刻が必要です"))?;
            let marks = state.impacts.iter().filter(|b| b.event.time_s <= t && b.event.depth_m > 0.).count();
            let probe = if marks > 0 { Some(sample::probe(fresh.land(store, &state)?.model.as_deref(), &frame)?) } else { None };
            let grains = frame.batches.iter().filter(|b| b.is_particle()).map(|b| b.worlds.len()).sum::<usize>();
            warnings.push(format!("効果は {t} 秒の静止形状です。跡 {marks} 件、生存粒 {grains} 個。UE での再シミュレーションは含みません"));
            Some(json!({"time_s":t,"marks":marks,"probe":probe,"grains":grains,"impacts":state.impacts,
                "weather":state.weather,"usage":state.usage,"bodies":state.bodies,"max_flight_s":2,"snow_period_m":4}))
        } else {
            None
        };
        let format = if dynamic { "kai.unreal.v2" } else { "kai.unreal.v1" };
        let mut data = json!({
            "format":format,"nonce":new_id("ue"),"project_id":project_id,"world_id":id,"generation":generation,
            "head":at.head,"glb_sha256":digest,"time":time,"duration":state.duration(),
            "glb_space":"m RH +Y up, camera -Z","target_space":"cm LH +Z up, (-z,x,y)*100",
            "sequence":sequence,"actors":actors,"nodes":state.nodes,"scatters":state.scatters,"cameras":state.cameras,"camera_targets":camera_targets,
            "active_camera":state.active_camera,"lights":state.lights,"environment":state.environment,
            "terrain":state.terrain,"roads":state.roads,"warnings":warnings
        });
        if let Some(sample) = effects {
            data["effects"] = sample;
        } else if state.has_conditions() {
            data["conditions"] = json!({"weather":state.weather,"usage":state.usage,"bodies":state.bodies});
        }
        let manifest = serde_json::to_vec(&data).map_err(|_| KaiError::invalid("Unreal の台帳を作れません"))?;
        if manifest.len() > MANIFEST {
            return Err(KaiError::new("limit_exceeded", "台帳が 32 MiB を超えます。世界を分けてください"));
        }
        let transfer = sha256(&manifest);
        let dir = format!("exports/unreal-{transfer}");
        fs::create_dir(store.path(&dir)?)?;
        let glb = self.write_new(store, &dir, "scene.glb", &bytes)?;
        // 台帳を最後に置く。中断時は不完全な GLB を読み込まない。
        let path = self.write_new(store, &dir, "manifest.json", &manifest)?;
        Ok(json!({"path":path,"glb":glb,"transfer_id":transfer,"sha256":digest,"generation":generation,
            "world_id":id,"sequence_frames":frame_count,"bytes":bytes.len(),"instances":frame.instances,"cameras":cameras.len(),"warnings":warnings}))
    }

    /// UE の出力は比較資料。読み取るのは数値と照合用の識別子だけで、編集には変換しない。
    pub fn inspect_unreal(&self, store: &Store, id: &str, transfer: &str) -> Result<Value> {
        if transfer.len() != 64 || !transfer.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) {
            return Err(KaiError::invalid("transfer_id は書き出したときの英小文字と数字の 64 桁です"));
        }
        let dir = format!("exports/unreal-{transfer}");
        let manifest = bounded_read(store, &format!("{dir}/manifest.json"), MANIFEST)?;
        if sha256(&manifest) != transfer {
            return Err(KaiError::corrupt("台帳が変わっています"));
        }
        let source: Source = serde_json::from_slice(&manifest).map_err(|_| KaiError::corrupt("台帳を読み取れません"))?;
        let (project, at, _) = snapshot(store, id)?;
        let dynamic = source.effects.is_some();
        if source.format != (if dynamic { "kai.unreal.v2" } else { "kai.unreal.v1" })
            || source.project_id != project
            || source.world_id != id
            || source.generation != at.generation
            || source.head != at.head
        {
            return Err(KaiError::conflict("作品・世界・版が書き出したときと違います"));
        }
        let path = store.path(&format!("{dir}/scene.glb"))?;
        if !path.is_file() || path.metadata()?.len() > glb::MAX_BYTES as u64 || sha256_file(&path)?.0 != source.glb_sha256 {
            return Err(KaiError::corrupt("GLB が変わっています"));
        }
        let data = bounded_read(store, &format!("{dir}/result.json"), REPORT)?;
        let report: Report = serde_json::from_slice(&data).map_err(|_| KaiError::corrupt("Unreal の測定記録を読み取れません"))?;
        if report.format != (if dynamic { "kai.unreal.result.v2" } else { "kai.unreal.result.v1" })
            || report.transfer_id != transfer
            || report.glb_sha256 != source.glb_sha256
        {
            return Err(KaiError::conflict("別の書き出しに対する結果です"));
        }
        discrepancies(&source, report)
    }
}

fn camera_differences(source: &Source, pairs: &[CameraPair], matched: &HashSet<usize>) -> Result<Vec<Value>> {
    let invalid = || KaiError::corrupt("カメラの種類・姿勢・画角か照合先が不正です");
    if pairs.len() > 64 || source.camera_targets.len() > 64 {
        return Err(invalid());
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for pair in pairs {
        let actor = source.actors.get(pair.index).ok_or_else(invalid)?;
        let t = source.camera_targets.iter().find(|t| t.index == pair.index).ok_or_else(invalid)?;
        if !seen.insert(pair.index)
            || pair.label != actor.label
            || actor.size_cm.is_some()
            || pair.import.is_some() != matched.contains(&pair.index)
            || !(1.0..=2000.0).contains(&t.focal_length_mm)
            || !(1.0..=200.0).contains(&t.sensor_height_mm)
        {
            return Err(invalid());
        }
        let basis = |f: [f32; 3], u: [f32; 3]| {
            let (f, u) = (Vec3::from(f), Vec3::from(u));
            if !f.is_normalized() || !u.is_normalized() || f.dot(u).abs() > 1e-4 {
                return Err(invalid());
            }
            Ok((f, u))
        };
        let (forward, up) = basis(t.forward, t.up)?;
        let angle = |a: Vec3, b: Vec3| a.cross(b).length().atan2(a.dot(b)).to_degrees();
        let fov = |aspect: f32| 2.0 * (t.sensor_height_mm * aspect / (2.0 * t.focal_length_mm)).atan().to_degrees();
        let check = |r: &CameraReading| {
            let (f, u) = basis(r.forward, r.up)?;
            let offset = Vec3::from(r.origin_cm) - Vec3::from(actor.origin_cm);
            if !offset.is_finite() || ![r.vfov_deg, r.hfov_deg].iter().all(|v| *v > 0.0 && *v < 180.0) {
                return Err(invalid());
            }
            Ok(json!({"origin_delta_cm":offset.to_array(),"forward_deg":angle(forward,f),"up_deg":angle(up,u),
                "vfov_delta_deg":r.vfov_deg-fov(1.0),"hfov_delta_deg":r.hfov_deg-fov(16.0/9.0)}))
        };
        out.push(json!({"owner":actor.owner,"label":actor.label,"import":pair.import.as_ref().map(check).transpose()?,"cine":check(&pair.cine)?}));
    }
    Ok(out)
}

fn discrepancies(source: &Source, report: Report) -> Result<Value> {
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for observed in report.actors {
        let target = source.actors.get(observed.index).ok_or_else(|| KaiError::corrupt("未登録の配置です"))?;
        if target.label != observed.label
            || !seen.insert(observed.index)
            || observed.size_cm.is_some() != target.size_cm.is_some()
            || observed.size_cm.is_some_and(|size| size.iter().any(|v| *v < 0.0))
        {
            return Err(KaiError::corrupt("測定した配置の種類・名前が違うか、重複しています"));
        }
        let delta = |a: [f32; 3], b: [f32; 3]| Vec3::from(a) - Vec3::from(b);
        let offset = delta(observed.origin_cm, target.origin_cm);
        let size = observed.size_cm.zip(target.size_cm).map(|(a, b)| delta(a, b));
        let largest = offset.abs().max_element().max(size.unwrap_or_default().abs().max_element());
        if !largest.is_finite() {
            return Err(KaiError::corrupt("測定範囲を超えています"));
        }
        if source.effects.is_some() && target.owner == "@grain" && largest > 0.01 {
            return Err(KaiError::new("incomplete", "粒の位置または大きさが一致しません"));
        }
        rows.push((largest, observed.index, offset, size));
    }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    let worst: Vec<_> = rows
        .iter()
        .take(20)
        .map(|(_, i, o, s)| {
            let t = &source.actors[*i];
            json!({"index":i,"owner":t.owner,"instance":t.instance,"origin_delta_cm":o.to_array(),"size_delta_cm":s.map(|v|v.to_array())})
        })
        .collect();
    let cameras = camera_differences(source, &report.cameras, &seen)?;
    let mut probe_error = None;
    if let Some(sample) = &source.effects {
        if report.preview_cut.is_none() {
            return Err(KaiError::new("incomplete", "確認カットの有無を確認できません"));
        }
        if seen.len() != source.actors.len()
            || cameras.len() != source.camera_targets.len()
            || sample.grains != source.actors.iter().filter(|a| a.owner == "@grain").count()
        {
            return Err(KaiError::new("incomplete", "効果の照合に必要な配置かカメラが不足しています"));
        }
        match (&sample.probe, report.probe_cm) {
            (None, None) => {}
            (Some(p), Some(actual)) => {
                probe_error = Some(p.error_cm(actual).ok_or_else(|| KaiError::new("incomplete", "変形後の位置を原形と区別できません"))?);
            }
            _ => return Err(KaiError::new("incomplete", "変形後の代表頂点を確認できません")),
        }
    }
    Ok(
        json!({"preview_cut":report.preview_cut,"probe_error_cm":probe_error,"generation":source.generation,"matched":rows.len(),"unmatched":source.actors.len()-rows.len(),
      "cameras":cameras,"cameras_unmeasured":source.actors.iter().filter(|t| t.size_cm.is_none()).count()-cameras.len(),
      "max_axis_delta_cm":rows.first().map(|v|v.0),"largest":worst,"limitations":"UE の報告値。カメラの画角は16:9基準。メッシュの回転・材質・光・キー・撮影画像は未確認です"}),
    )
}

// Integrity: INV-013
#[test]
fn unreal_size_excludes_vertices_left_behind_by_a_cut() {
    use kai_geom::{Mesh, Model, Part};
    let face = |x| Part {
        name: "斜面".into(),
        parent: None,
        object: None,
        mesh: Mesh {
            positions: vec![[0., -40., 10.], [x, 2., 3.], [x, 3., 5.], [x, 8., 4.], [30., 90., 50.]],
            indices: vec![2, 3, 1],
            ..Default::default()
        },
        material: Default::default(),
        textures: Default::default(),
    };
    let mut model = Model { parts: vec![face(-1.), face(5.)], ..Default::default() };
    let bounds = actor_bounds(&model).unwrap();
    assert_eq!(bounds.min, [-1., 2., 3.]);
    assert_eq!(bounds.max, [5., 8., 5.]);
    model.parts[1].mesh.indices[1] = 5;
    assert!(actor_bounds(&model).is_err());
    model.parts[1].mesh.indices[1] = 3;
    model.parts[1].mesh.positions[3][0] = f32::NAN;
    assert!(actor_bounds(&model).is_err());
    assert!(actor_bounds(&Model::default()).is_err());
}
