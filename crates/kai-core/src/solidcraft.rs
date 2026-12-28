//! SolidCraft アダプター (ADR 0008)。Blender と同じ部品の指定から、決まったコマンドだけのスクリプトを組み立てる。
//!
//! SolidCraft は mm・Z が上。kai (x, y, z) m = solidcraft (x, -z, y) × 1000 mm。

use crate::blender::{Install, MEMORY_LIMIT, PartSpec, Shape, parse_version};
use crate::model::SolidMeasurement;
use crate::process::{self, Outcome, Spec};
use crate::{KaiError, Result};
use glam::{DQuat, DVec3};
use kai_geom::{Check, Material, Model, Transform, measure};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 界が組み立てるスクリプトに現れてよいコマンドのすべて。
pub const COMMANDS: [&str; 10] = [
    "solid.box",
    "solid.sphere",
    "solid.cylinder",
    "solid.cone",
    "solid.torus",
    "solid.fillet",
    "solid.combine",
    "solid.move",
    "inspect.measure",
    "appearance.assign",
];
pub const TESTED: (u32, u32) = (0, 75);
const CUTTER: &str = "kai_cutter";

pub fn detect() -> Result<Install> {
    if let Some(p) = std::env::var_os("KAI_SOLIDCRAFT") {
        return probe(Path::new(&p));
    }
    let exe = if cfg!(windows) { "solidcraft-cli.exe" } else { "solidcraft-cli" };
    let mut found: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles", "USERPROFILE"] {
        let Some(base) = std::env::var_os(var) else { continue };
        // 展開したフォルダが 1 段か 2 段深くなっていてもよい
        let mut level = vec![Path::new(&base).join("SolidCraft")];
        for _ in 0..3 {
            found.extend(level.iter().map(|d| d.join(exe)).filter(|p| p.is_file()));
            level = level
                .iter()
                .filter_map(|d| std::fs::read_dir(d).ok())
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
        }
    }
    found.iter().filter_map(|p| probe(p).ok()).max_by_key(|i| parse_version(&i.version)).ok_or_else(|| {
        KaiError::new(
            "engine_unavailable",
            "SolidCraft 0.75 以降が見つかりません。導入するか、環境変数 KAI_SOLIDCRAFT に solidcraft-cli.exe の場所を指定してください",
        )
    })
}

pub fn probe(exe: &Path) -> Result<Install> {
    if !exe.is_file() {
        return Err(KaiError::new("engine_unavailable", "指定された場所に SolidCraft がありません"));
    }
    let version = process::first_line_version(exe, "solidcraft-cli ")?
        .ok_or_else(|| KaiError::new("engine_unavailable", "SolidCraft の版を確認できません"))?;
    match parse_version(&version) {
        Some((a, b, _)) if (a, b) >= TESTED => Ok(Install { exe: exe.to_path_buf(), version }),
        _ => Err(KaiError::new("engine_unavailable", format!("SolidCraft {version} には未対応です (0.75 以降が必要)"))),
    }
}

pub fn capabilities() -> Value {
    json!({
        "generate": {"shapes": ["box", "sphere", "cylinder", "cone", "torus"], "cuts": true, "bevel": ["box", "cylinder", "cone"], "edit_existing": false, "exact_solid": true},
        "outputs": ["sc", "step", "glb"], "raw_commands": false
    })
}

/// 依頼した部品と、測って確かめるための手がかり。
struct Placed {
    rotation: DQuat,
    translation: DVec3,
    /// 丸めやくり抜きの前の寸法が入る、結果の番号
    raw: usize,
    /// 加工後・置く前の計測が入る、結果の番号
    local: usize,
}

pub struct Plan {
    pub script: Value,
    placed: Vec<Placed>,
}

fn mm(kai: [f32; 3]) -> DVec3 {
    let [x, y, z] = kai.map(exact);
    DVec3::new(x, -z, y) * 1000.0
}

/// 0.1f32 を 0.100000001 ではなく 0.1 として CAD へ渡す。
fn exact(v: f32) -> f64 {
    v.to_string().parse().unwrap_or(f64::from(v))
}

fn turn(deg: [f32; 3]) -> DQuat {
    let [x, y, z] = deg.map(|d| exact(d).to_radians());
    let q = DQuat::from_euler(glam::EulerRot::XYZ, x, y, z);
    // 軸の置き換えは回転なので、回転軸だけを移せばよい
    DQuat::from_xyzw(q.x, -q.z, q.y, q.w).normalize()
}

fn round_only(part: &str, a: f32, b: f32) -> Result<f64> {
    if a == b {
        return Ok(exact(a) * 1000.0);
    }
    Err(KaiError::new("unsupported", format!("「{part}」: SolidCraft では楕円の形を作れません。丸い方向の寸法を同じにしてください")))
}

/// 原点を中心にした形を作るコマンド。
fn shape(label: &str, body: &str, shape: Shape, size: [f32; 3]) -> Result<Value> {
    let [x, y, z] = size.map(|v| exact(v) * 1000.0);
    Ok(match shape {
        Shape::Box => step("solid.box", json!({"body_name": body, "center": [0, 0, 0], "length": x, "width": z, "height": y})),
        Shape::Sphere => {
            round_only(label, size[0], size[1])?;
            step("solid.sphere", json!({"body_name": body, "center": [0, 0, 0], "diameter": round_only(label, size[0], size[2])?}))
        }
        Shape::Cylinder | Shape::Cone => {
            let d = round_only(label, size[0], size[2])?;
            let name = if shape == Shape::Cone { "solid.cone" } else { "solid.cylinder" };
            step(name, json!({"body_name": body, "base": [0, 0, -y / 2.0], "axis": [0, 0, 1], "diameter": d, "height": y}))
        }
        Shape::Loft => {
            let why = format!("「{label}」: SolidCraft では滑らかな曲面 (loft) を作れません。blender_generate を使ってください");
            return Err(KaiError::new("unsupported", why));
        }
        Shape::Torus => {
            let d = round_only(label, size[0], size[2])?;
            step("solid.torus", json!({"body_name": body, "center": [0, 0, 0], "major": (d - y) / 2.0, "minor": y / 2.0}))
        }
    })
}

fn step(command: &str, params: Value) -> Value {
    json!({"command": command, "params": params})
}

/// 丸める辺の上の点。
fn rims(p: &PartSpec) -> Result<Vec<[f64; 3]>> {
    let [x, y, z] = p.size.map(|v| exact(v) * 500.0);
    let s = [1.0, -1.0];
    match p.shape {
        Shape::Box => {
            let mut e = Vec::new();
            for a in s {
                for b in s {
                    e.extend([[a * x, b * z, 0.0], [0.0, a * z, b * y], [a * x, 0.0, b * y]]);
                }
            }
            Ok(e)
        }
        Shape::Cylinder => Ok(vec![[x, 0.0, y], [x, 0.0, -y]]),
        Shape::Cone => Ok(vec![[x, 0.0, -y]]),
        _ => Err(KaiError::new("unsupported", format!("「{}」: この形に角の丸めは付けられません", p.name))),
    }
}

fn place(body: &str, q: DQuat, t: DVec3) -> Option<Value> {
    let (axis, angle) = q.to_axis_angle();
    if angle.abs() < 1e-12 && t.length() < 1e-9 {
        return None;
    }
    let mut p = json!({"bodies": [body], "translate": t.to_array()});
    if angle.abs() >= 1e-12 {
        p["origin"] = json!([0, 0, 0]);
        p["axis"] = json!(axis.to_array());
        p["angle"] = json!(angle.to_degrees());
    }
    Some(step("solid.move", p))
}

/// 依頼をスクリプトに直す。できない指定は、ここで断る。
pub fn plan(parts: &[PartSpec]) -> Result<Plan> {
    let mut script = Vec::new();
    let mut placed = Vec::new();
    for p in parts {
        // `*` は「すべてのボディ」の意味になる
        if p.name.trim() != p.name || p.name.contains('*') || p.name.starts_with(CUTTER) {
            return Err(KaiError::invalid(format!("「{}」: SolidCraft では使えない部品名です", p.name)));
        }
        script.push(shape(&p.name, &p.name, p.shape, p.size)?);
        let raw = script.len();
        script.push(step("inspect.measure", json!({"bodies": [p.name]})));
        if let Some(b) = &p.bevel {
            if p.size.iter().any(|v| b.width * 2.0 >= *v) {
                return Err(KaiError::invalid(format!("「{}」: 角の丸めは、いちばん短い寸法の半分より小さくしてください", p.name)));
            }
            script.push(step("solid.fillet", json!({"body": p.name, "edges": rims(p)?, "radius": exact(b.width) * 1000.0})));
        }
        for c in &p.cuts {
            script.push(shape(&p.name, CUTTER, c.shape, c.size)?);
            script.extend(place(CUTTER, turn(c.rotation_deg), mm(c.location)));
            script.push(step("solid.combine", json!({"target": p.name, "tools": [CUTTER], "operation": "cut"})));
        }
        let local = script.len();
        script.push(step("inspect.measure", json!({"bodies": [p.name]})));
        let (rotation, translation) = (turn(p.rotation_deg), mm(p.location));
        script.extend(place(&p.name, rotation, translation));
        script.push(step("appearance.assign", look(&p.name, &p.material)));
        placed.push(Placed { rotation, translation, raw, local });
    }
    script.push(step("inspect.measure", json!({})));
    Ok(Plan { script: json!(script), placed })
}

fn look(body: &str, m: &Material) -> Value {
    let srgb = |v: f32| {
        let s = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0).clamp(0.0, 255.0)
    };
    let c = [m.base_color[0], m.base_color[1], m.base_color[2]].map(srgb);
    let mut name: String = m.name.chars().filter(|c| !c.is_control()).take(60).collect();
    if name.trim().is_empty() {
        name = "材質".into();
    }
    json!({"bodies": [body], "color": c, "name": name, "pbr": {"metallic": m.metallic, "roughness": m.roughness.max(0.045), "dielectric_ior": 1.5}})
}

/// 渡せない材質の情報。黙って落とさない (INV-005)。
pub fn losses(parts: &[PartSpec], version: &str) -> Vec<String> {
    let mut out = Vec::new();
    if parts.iter().any(|p| p.material.emissive.iter().any(|v| *v > 0.0)) {
        out.push("発光は SolidCraft に渡していません".into());
    }
    if parts.iter().any(|p| p.material.base_color[3] < 1.0) {
        out.push("透明度は SolidCraft に渡していません".into());
    }
    if parts.iter().any(|p| p.material.roughness < 0.045) {
        out.push("粗さは SolidCraft の下限の 0.045 にしました".into());
    }
    if parse_version(version).is_none_or(|(a, b, _)| (a, b) != TESTED) {
        out.push(format!("SolidCraft {version} では試験していません (試験済みは 0.75 系)"));
    }
    out
}

/// スクリプトを 1 回動かし、各コマンドの結果を返す。
pub fn run(install: &Install, dir: &Path, plan: &Plan, timeout: Duration, cancelled: impl FnMut() -> bool) -> Result<Vec<Value>> {
    std::fs::write(dir.join("script.json"), plan.script.to_string())?;
    let home = dir.join("home");
    std::fs::create_dir_all(&home)?;
    let home_s = home.to_string_lossy().into_owned();
    let env = ["TEMP", "TMP", "USERPROFILE", "APPDATA", "LOCALAPPDATA"].iter().map(|k| (k.to_string(), home_s.clone())).collect();
    let args = [
        "run",
        "script.json",
        "--save",
        "source.sc",
        "--out",
        "solid.step",
        "--out",
        "display.glb",
        "--results",
        "--json-out",
        "result.json",
    ];
    let mut last = String::new();
    let outcome = process::run(
        Spec {
            exe: &install.exe,
            args: args.map(String::from).to_vec(),
            cwd: dir,
            env,
            log: dir.join("log.txt"),
            timeout,
            memory_limit: MEMORY_LIMIT,
        },
        |l| last = l.chars().take(300).collect(),
        cancelled,
    );
    let _ = std::fs::remove_dir_all(&home);
    let result: Value = std::fs::read(dir.join("result.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    match outcome? {
        Outcome::Cancelled => Err(KaiError::new("cancelled", "中止しました")),
        Outcome::TimedOut => {
            Err(KaiError::new("timeout", format!("SolidCraft が {} 秒以内に終わらなかったため止めました", timeout.as_secs())))
        }
        Outcome::Exited(0) => match result {
            Value::Array(r) if r.len() == plan.script.as_array().map_or(0, Vec::len) => Ok(r),
            _ => Err(KaiError::new("engine_failed", "SolidCraft は終了しましたが、結果が揃っていません")),
        },
        Outcome::Exited(c) => Err(KaiError::new(
            "engine_failed",
            match result["error"]["error"].as_str() {
                Some(e) => format!("SolidCraft が形状を作れませんでした: {}", e.chars().take(300).collect::<String>()),
                None => format!("SolidCraft が異常終了しました (終了コード {c})。ジョブのログを確認してください"),
            },
        )),
    }
}

fn point(v: &Value) -> Option<DVec3> {
    Some(DVec3::new(v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?))
}

fn body<'a>(measured: &'a Value, name: &str) -> Option<&'a Value> {
    measured["bodies"].as_array()?.iter().find(|b| b["name"] == name)
}

/// 依頼・ソリッド・表示用メッシュの 3 つを突き合わせる。
pub fn verify(plan: &Plan, parts: &[PartSpec], results: &[Value], model: &Model) -> (Option<SolidMeasurement>, Vec<Check>) {
    let mesh = &measure(model);
    let mut checks = Vec::new();
    let last = results.last().unwrap_or(&Value::Null);
    for (p, at) in parts.iter().zip(&plan.placed) {
        let title = format!("「{}」の寸法・位置・向きが依頼どおり (ソリッド)", p.name);
        let extent = |v: &Value| -> Option<[f64; 3]> {
            let size = point(&v["bbox"]["max"])? - point(&v["bbox"]["min"])?;
            Some([size.x, size.z, size.y].map(|v| v / 1000.0))
        };
        let read = || {
            let raw = extent(body(results.get(at.raw)?, &p.name)?)?;
            let (a, b) = (body(results.get(at.local)?, &p.name)?, body(last, &p.name)?);
            Some((raw, extent(a)?, point(&a["center_of_mass"])?, point(&b["center_of_mass"])?, b["closed"] == true))
        };
        let Some((raw, outer, before, after, closed)) = read() else {
            checks.push(Check::unverified("request.part", &title, "SolidCraft から部品の計測が届いていません"));
            continue;
        };
        let tol = p.size.iter().fold(1.0e-5f64, |a, b| a.max(exact(*b) * 1.0e-4));
        // 丸めやくり抜きで外形が小さくなるのは正しい (円錐の縁など)。依頼の寸法は加工前の形で確かめる
        let fits = (0..3).all(|i| (raw[i] - exact(p.size[i])).abs() <= tol && outer[i] <= exact(p.size[i]) + tol);
        // 重心が、頼んだ回転と移動のとおりに動いたか
        let off = (at.rotation * before + at.translation - after).length() / 1000.0;
        // 重心と大きさは、向きを間違えても合うことがある。表示用の形を依頼の回転と移動で戻し、置く前の寸法と比べる
        let mut want = Transform { translation: p.location, ..Default::default() };
        want.set_euler_deg(p.rotation_deg);
        let Some(back) = kai_geom::measure::size_before_placing(model, &p.name, want.matrix()) else {
            checks.push(Check::unverified("request.part", &title, "表示用の形に、この部品が見つかりません"));
            continue;
        };
        let turned = (0..3).map(|i| (f64::from(back[i]) - outer[i]).abs()).fold(0.0, f64::max);
        // 曲面を折れ線で近似する分と、原点から離れたときの f32 の丸めを見込む
        let slack = tol
            .max(p.size.iter().fold(0.0f64, |a, b| a.max(exact(*b))) * 1.0e-3)
            .max(p.location.iter().fold(0.0f64, |a, b| a.max(exact(*b).abs())) * 1.0e-6);
        checks.push(Check::new(
            "request.part",
            &title,
            fits && off <= tol && turned <= slack && closed,
            format!("依頼 {:?} m / 加工前 {raw:?} m / 加工後の外形 {outer:?} m / 位置の差 {off:.6} m / 向きを戻した寸法の差 {turned:.6} m / 閉じた立体 {closed}", p.size),
        ));
    }
    let solid = (|| {
        let mut b: Option<(DVec3, DVec3)> = None;
        for x in last["bodies"].as_array()? {
            let (lo, hi) = (point(&x["bbox"]["min"])?, point(&x["bbox"]["max"])?);
            b = Some(b.map_or((lo, hi), |(a, c)| (a.min(lo), c.max(hi))));
        }
        let (lo, hi) = b?;
        // 界の軸へ。Z は符号が変わるので、最小と最大が入れ替わる
        let (min, max) = ([lo.x, lo.z, -hi.y].map(|v| v / 1000.0), [hi.x, hi.z, -lo.y].map(|v| v / 1000.0));
        let t = &last["total"];
        let s = SolidMeasurement {
            size: std::array::from_fn(|i| max[i] - min[i]),
            volume: t["volume_mm3"].as_f64()? * 1e-9,
            area: t["area_mm2"].as_f64()? * 1e-6,
            faces: t["faces"].as_u64()?,
            edges: t["edges"].as_u64()?,
        };
        Some((s, min, max))
    })();
    match &solid {
        Some((s, min, max)) => {
            // 大きさだけでなく置き場所も比べる。書き出しで位置が失われても、寸法・体積・面積は変わらない
            let far = min.iter().chain(max).fold(0.0f64, |a, v| a.max(v.abs()));
            let tol = s.size.iter().fold(1.0e-5f64, |a, b| a.max(b * 1.0e-3)).max(far * 1.0e-6);
            let diff = mesh.bounds.map_or(f64::INFINITY, |b| {
                (0..3).map(|i| (min[i] - f64::from(b.min[i])).abs().max((max[i] - f64::from(b.max[i])).abs())).fold(0.0, f64::max)
            });
            checks.push(Check::new(
                "solid.bounds",
                "表示用メッシュの寸法と位置がソリッドに近い",
                diff <= tol,
                format!("ソリッド {min:?}〜{max:?} m / メッシュ {:?} / 差 {diff:.6} m / 許容 {tol:.6} m", mesh.bounds),
            ));
            for (id, title, a, b, unit) in [
                ("solid.volume", "表示用メッシュの体積がソリッドに近い", s.volume, mesh.volume, "m³"),
                ("solid.area", "表示用メッシュの表面積がソリッドに近い", s.area, Some(mesh.area), "m²"),
            ] {
                checks.push(match b {
                    Some(b) => {
                        let e = (b - a) / a * 100.0;
                        Check::new(
                            id,
                            title,
                            e.abs() <= 0.5,
                            format!("ソリッド {a:.9} {unit} / メッシュ {b:.9} {unit} / 差 {e:+.4}% / 許容 0.5%"),
                        )
                    }
                    None => Check::unverified(id, title, "メッシュが閉じていないため、体積を求められません"),
                });
            }
        }
        None => checks.push(Check::unverified(
            "solid.bounds",
            "表示用メッシュがソリッドに近い",
            "SolidCraft からソリッドの計測が届いていません",
        )),
    }
    (solid.map(|s| s.0), checks)
}
