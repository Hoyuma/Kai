//! Blender アダプター。定義済みワーカーを外部プロセスとして動かす (ADR 0004)。

use crate::process::{self, Outcome, Spec};
use crate::{KaiError, Result};
use kai_geom::{Loft, Material, Mesh, loft};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

const WORKER: &str = include_str!("../worker/kai_worker.py");
pub const MIN_VERSION: (u32, u32) = (4, 2);
pub(crate) const MEMORY_LIMIT: u64 = 12 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Install {
    pub exe: PathBuf,
    pub version: String,
}

/// KAI_BLENDER の指定、無ければ決まった場所から、最も新しい版を選ぶ。
pub fn detect() -> Result<Install> {
    if let Some(p) = std::env::var_os("KAI_BLENDER") {
        return probe(Path::new(&p));
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    for (var, sub) in [("ProgramFiles", "Blender Foundation"), ("USERPROFILE", "Blender")] {
        if let Some(base) = std::env::var_os(var)
            && let Ok(rd) = std::fs::read_dir(Path::new(&base).join(sub))
        {
            dirs.extend(rd.flatten().map(|e| e.path()));
        }
    }
    let exe = if cfg!(windows) { "blender.exe" } else { "blender" };
    dirs.iter()
        .map(|d| d.join(exe))
        .filter(|p| p.is_file())
        .filter_map(|p| probe(&p).ok())
        .max_by_key(|i| parse_version(&i.version))
        .ok_or_else(|| {
            KaiError::new(
                "engine_unavailable",
                "Blender 4.2 以降が見つかりません。導入するか、環境変数 KAI_BLENDER に blender.exe の場所を指定してください",
            )
        })
}

pub(crate) fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let mut it = v.split('.').map(|s| s.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok());
    Some((it.next()??, it.next()??, it.next().flatten().unwrap_or(0)))
}

pub fn probe(exe: &Path) -> Result<Install> {
    if !exe.is_file() {
        return Err(KaiError::new("engine_unavailable", "指定された場所に Blender がありません"));
    }
    let version = process::first_line_version(exe, "Blender ")?;
    let version = version.ok_or_else(|| KaiError::new("engine_unavailable", "Blender の版を確認できません"))?;
    match parse_version(&version) {
        Some((a, b, _)) if (a, b) >= MIN_VERSION => Ok(Install { exe: exe.to_path_buf(), version }),
        _ => Err(KaiError::new("engine_unavailable", format!("Blender {version} には未対応です (4.2 以降が必要)"))),
    }
}

// ---- 依頼の形 ----

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Box,
    Sphere,
    Cylinder,
    Cone,
    Torus,
    /// 断面をつないだ曲面 (ADR 0011)
    Loft,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bevel {
    pub width: f32,
    #[serde(default = "three")]
    pub segments: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    pub shape: Shape,
    #[serde(default)]
    pub size: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loft: Option<Loft>,
    /// 部品の中心から
    #[serde(default)]
    pub location: [f32; 3],
    #[serde(default)]
    pub rotation_deg: [f32; 3],
    #[serde(default = "segments")]
    pub segments: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartSpec {
    pub name: String,
    pub shape: Shape,
    /// 界の軸での外形 [x, y, z] (m)。loft では 0 のまま使わない
    #[serde(default)]
    pub size: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loft: Option<Loft>,
    #[serde(default)]
    pub location: [f32; 3],
    #[serde(default)]
    pub rotation_deg: [f32; 3],
    #[serde(default = "segments")]
    pub segments: u32,
    #[serde(default)]
    pub bevel: Option<Bevel>,
    #[serde(default)]
    pub cuts: Vec<Cut>,
    #[serde(default)]
    pub material: Material,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditSpec {
    pub object: String,
    #[serde(default)]
    pub delete: bool,
    pub size: Option<[f32; 3]>,
    pub location: Option<[f32; 3]>,
    pub rotation_deg: Option<[f32; 3]>,
    pub bevel: Option<Bevel>,
    pub material: Option<Material>,
}

fn three() -> u32 {
    3
}
fn segments() -> u32 {
    32
}

/// 形と寸法の組を確かめる。loft は点が寸法を決めるので、`size` と両方を受け取らない。
fn check_shape(name: &str, shape: Shape, size: &[f32; 3], loft: &Option<Loft>) -> Result<Option<Mesh>> {
    match (shape, loft) {
        (Shape::Loft, None) => Err(KaiError::invalid(format!("「{name}」: loft には断面の指定 (loft) が必要です"))),
        (Shape::Loft, Some(_)) if *size != [0.0; 3] => {
            Err(KaiError::invalid(format!("「{name}」: loft の寸法は断面の点で決まります。size は指定しないでください")))
        }
        (Shape::Loft, Some(l)) => {
            let mesh = l.build().map_err(|e| KaiError::new(e.code, format!("「{name}」: {}", e.message)))?;
            Ok(Some(mesh))
        }
        (_, Some(_)) => Err(KaiError::invalid(format!("「{name}」: 断面 (loft) は shape が loft のときだけ使えます"))),
        _ => Ok(None),
    }
}

fn check_dims(size: &[f32; 3], loc: &[f32; 3], rot: &[f32; 3], seg: u32) -> Result<()> {
    if !size.iter().all(|v| (1.0e-4..=1.0e4).contains(v)) {
        return Err(KaiError::invalid("寸法は 0.0001〜10000 m で指定してください"));
    }
    if !loc.iter().chain(rot).all(|v| v.is_finite() && v.abs() <= 1.0e5) {
        return Err(KaiError::invalid("位置か回転の値が不正です"));
    }
    if !(4..=256).contains(&seg) || !seg.is_multiple_of(4) {
        return Err(KaiError::invalid("分割数は 4〜256 の 4 の倍数で指定してください"));
    }
    Ok(())
}

fn check_bevel(b: &Option<Bevel>) -> Result<()> {
    match b {
        Some(b) if !(1.0e-5..=1.0e3).contains(&b.width) || !(1..=16).contains(&b.segments) => {
            Err(KaiError::invalid("角の丸めは幅 0.00001 m 以上、分割 1〜16 で指定してください"))
        }
        _ => Ok(()),
    }
}

fn check_text(s: &str) -> Result<()> {
    // Blender の名前は 63 バイトまで。超えると黙って切られ、部品を取り違える
    if s.trim().is_empty() || s.len() > 60 || s.chars().any(char::is_control) {
        return Err(KaiError::invalid("部品の名前は 60 バイト以内 (日本語なら 20 文字まで) で指定してください"));
    }
    Ok(())
}

pub fn check_parts(parts: &[PartSpec], edits: &[EditSpec]) -> Result<()> {
    if parts.len() + edits.len() > 500 || parts.iter().map(|p| p.cuts.len()).sum::<usize>() > 200 {
        return Err(KaiError::new("limit_exceeded", "部品は 500 個、切り抜きは合計 200 個までです"));
    }
    // 重い計算を始める前に、数だけで分かる上限を見る
    let lofts = parts.iter().flat_map(|p| p.loft.iter().chain(p.cuts.iter().filter_map(|c| c.loft.as_ref())));
    if lofts.map(Loft::triangle_limit).fold(0, usize::saturating_add) > 5 * loft::MAX_TRIANGLES {
        return Err(KaiError::new("limit_exceeded", "曲面の三角形は、依頼全体で 100 万枚までです。steps を減らしてください"));
    }
    let mut names = std::collections::HashSet::new();
    for p in parts {
        check_text(&p.name)?;
        if !names.insert(&p.name) {
            return Err(KaiError::invalid(format!("部品の名前「{}」が重複しています", p.name)));
        }
        let dims = |shape, size: &[f32; 3]| if shape == Shape::Loft { [1.0; 3] } else { *size };
        check_shape(&p.name, p.shape, &p.size, &p.loft)?;
        check_dims(&dims(p.shape, &p.size), &p.location, &p.rotation_deg, p.segments)?;
        if p.shape == Shape::Loft && p.bevel.is_some() {
            return Err(KaiError::new(
                "unsupported",
                format!("「{}」: loft に角の丸めは付けられません。断面の点で丸みを作ってください", p.name),
            ));
        }
        if p.shape == Shape::Torus && p.size[1] * 2.0 > p.size[0].min(p.size[2]) {
            return Err(KaiError::invalid("トーラスの太さ (size の y) は直径の半分以下にしてください"));
        }
        for c in &p.cuts {
            check_shape(&p.name, c.shape, &c.size, &c.loft)?;
            check_dims(&dims(c.shape, &c.size), &c.location, &c.rotation_deg, c.segments)?;
        }
        check_bevel(&p.bevel)?;
        p.material.check()?;
    }
    for e in edits {
        check_text(&e.object)?;
        check_dims(&e.size.unwrap_or([1.0; 3]), &e.location.unwrap_or_default(), &e.rotation_deg.unwrap_or_default(), 4)?;
        check_bevel(&e.bevel)?;
        if let Some(m) = &e.material {
            m.check()?;
        }
    }
    Ok(())
}

impl PartSpec {
    pub fn uses_loft(&self) -> bool {
        self.loft.is_some() || self.cuts.iter().any(|c| c.loft.is_some())
    }

    /// 頼んだ外形。loft では、界が計算した面から求める。
    pub fn nominal_size(&self) -> Result<[f32; 3]> {
        Ok(match &self.loft {
            Some(l) => kai_geom::measure::bounds_of(&l.build()?, glam::Mat4::IDENTITY).map(|b| b.size()).unwrap_or_default(),
            None => self.size,
        })
    }
}

/// ワーカーに渡す部品。loft は断面ではなく、界が計算した面にして渡す。
pub fn worker_parts(parts: &[PartSpec]) -> Result<Value> {
    let fill = |v: &mut Value, l: &Option<Loft>| -> Result<()> {
        if let (Some(l), Some(o)) = (l, v.as_object_mut()) {
            let m = l.build()?;
            o.remove("loft");
            o.insert("mesh".into(), json!({"positions": m.positions, "triangles": m.indices.as_chunks::<3>().0}));
        }
        Ok(())
    };
    let mut out = Vec::with_capacity(parts.len());
    for p in parts {
        let mut v = json!(p);
        fill(&mut v, &p.loft)?;
        for (i, c) in p.cuts.iter().enumerate() {
            fill(&mut v["cuts"][i], &c.loft)?;
        }
        out.push(v);
    }
    Ok(json!(out))
}

/// 人と AI に見せるための依頼。断面の点は数が多いので、数だけにして、省いたと書く。
pub fn outline(mut params: Value) -> Value {
    let brief = |v: &mut Value| {
        if let Some(s) = v["loft"]["sections"].as_array() {
            let n = s.first().and_then(Value::as_array).map_or(0, Vec::len);
            v["loft"]["sections"] = json!(format!("断面 {} 個 × {n} 点 (ここでは省略。revision_inspect で読める)", s.len()));
        }
    };
    for p in params["parts"].as_array_mut().into_iter().flatten() {
        if p["loft"].is_object() {
            brief(p);
        }
        for c in p["cuts"].as_array_mut().into_iter().flatten().filter(|c| c["loft"].is_object()) {
            brief(c);
        }
    }
    params
}

#[derive(Debug, Clone, Deserialize)]
pub struct Measured {
    pub size: [f32; 3],
    pub triangles: usize,
    pub area: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PartReport {
    pub requested: String,
    /// Blender での実際の名前 (重なると番号が付く)
    pub object: String,
    /// 丸めやくり抜きの前の寸法
    pub size: [f32; 3],
    /// 加工後の外形
    pub outer: [f32; 3],
    pub location: [f32; 3],
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Report {
    pub ok: bool,
    pub error: Option<String>,
    pub device: Option<String>,
    pub measured: Option<Measured>,
    #[serde(default)]
    pub parts: Vec<PartReport>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// ワーカーを 1 回動かす。`dir` はこのジョブ専用のフォルダ。
pub fn run_worker(
    install: &Install,
    dir: &Path,
    request: &Value,
    timeout: Duration,
    mut progress: impl FnMut(Option<f32>, &str),
    cancelled: impl FnMut() -> bool,
) -> Result<Report> {
    std::fs::write(dir.join("kai_worker.py"), WORKER)?;
    std::fs::write(dir.join("request.json"), request.to_string())?;
    let home = dir.join("home");
    std::fs::create_dir_all(&home)?;
    let home_s = home.to_string_lossy().into_owned();
    let env = ["TEMP", "TMP", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "BLENDER_USER_RESOURCES"]
        .iter()
        .map(|k| (k.to_string(), home_s.clone()))
        .collect();
    let args = [
        "--background",
        "--factory-startup",
        "--disable-autoexec",
        "--offline-mode",
        "--python-exit-code",
        "3",
        "--python",
        "kai_worker.py",
        "--",
        "request.json",
    ];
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
        |line| {
            if let Some(v) = line.strip_prefix("KAI_PROGRESS ").and_then(|j| serde_json::from_str::<Value>(j).ok()) {
                progress(v["progress"].as_f64().map(|p| p as f32), v["message"].as_str().unwrap_or(""));
            }
        },
        cancelled,
    );
    let _ = std::fs::remove_dir_all(&home);
    let report: Option<Report> = std::fs::read(dir.join("report.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
    match outcome? {
        Outcome::Cancelled => Err(KaiError::new("cancelled", "中止しました")),
        Outcome::TimedOut => {
            Err(KaiError::new("timeout", format!("Blender が {} 秒以内に終わらなかったため止めました", timeout.as_secs())))
        }
        Outcome::Exited(0) => match report {
            Some(r) if r.ok => Ok(r),
            _ => Err(KaiError::new("engine_failed", "Blender は終了しましたが、結果がありません")),
        },
        Outcome::Exited(c) => Err(KaiError::new(
            "engine_failed",
            report
                .and_then(|r| r.error)
                .unwrap_or_else(|| format!("Blender が異常終了しました (終了コード {c})。処理のログを確認してください")),
        )),
    }
}

pub fn capabilities() -> Value {
    json!({
        "generate": {"shapes": ["box", "sphere", "cylinder", "cone", "torus", "loft"], "cuts": true, "bevel": ["box", "sphere", "cylinder", "cone", "torus"], "edit_existing": true},
        "render": {"engine": "cycles", "max_width": 4096, "max_height": 4096, "max_samples": 1024},
        "world_render": {"engine": "cycles", "max_width": 4096, "max_height": 4096, "max_samples": 4096,
            "lens": ["f_stop", "focus_distance_m", "aperture_blades"], "cpu": true, "haze": false, "motion_blur": false},
        "import": ["blend"], "open_gui": true, "arbitrary_python": false
    })
}
