use kai_core::{Kai, KaiError, Result};
use kai_render::Headless;
use std::path::Path;

/// 接続設定を作って表示する。利用者の設定ファイルには書き込まない。
pub fn config(client: &str, workspace: &Path) -> Result<String> {
    let exe = std::env::current_exe()?.to_string_lossy().into_owned();
    let ws = workspace.to_string_lossy().into_owned();
    match client {
        "claude" => {
            let v = serde_json::json!({"mcpServers": {"kai": {"type": "stdio", "command": exe, "args": ["--workspace", ws, "mcp"]}}});
            Ok(serde_json::to_string_pretty(&v).expect("json"))
        }
        // TOML のリテラル文字列 ('...') なら \ をそのまま書ける
        "codex" if !exe.contains('\'') && !ws.contains('\'') => Ok(format!(
            "[mcp_servers.kai]\ncommand = '{exe}'\nargs = ['--workspace', '{ws}', 'mcp']\nstartup_timeout_sec = 20\ntool_timeout_sec = 120"
        )),
        "codex" => Err(KaiError::invalid("パスに ' が含まれるため設定を作れません")),
        _ => Err(KaiError::invalid("claude か codex を指定してください")),
    }
}

pub fn doctor(kai: &Kai) -> Result<String> {
    let line = |ok: bool, name: &str, d: String| format!("{} {name}: {d}", if ok { "[OK]" } else { "[--]" });
    let show = |r: Result<String>, name: &str| match r {
        Ok(s) => line(true, name, s),
        Err(e) => line(false, name, e.message),
    };
    let ws = std::fs::create_dir_all(&kai.workspace).map(|()| kai.workspace.display().to_string()).map_err(KaiError::from);
    Ok([
        line(true, "界", env!("CARGO_PKG_VERSION").into()),
        show(ws, "保存先"),
        show(Headless::default().adapter(), "GPU"),
        show(kai.blender().map(|b| format!("{} ({})", b.version, b.exe.display())), "Blender"),
        show(kai.solidcraft().map(|b| format!("{} ({})", b.version, b.exe.display())), "SolidCraft"),
    ]
    .join("\n"))
}

/// 1920×1080・4x MSAA・影ありで、GPU の完了まで待った 1 枚の時間を測る。画面への表示は含まない。
pub fn bench() -> Result<String> {
    use kai_core::geom::{Material, Model, Part, Primitive, measure};
    let h = Headless::default();
    let mut out = vec![format!("GPU: {} / 1920x1080 / 4x MSAA / 影 2048 / 各 120 枚", h.adapter()?)];
    out.push("三角形 | 物体 | 中央値 ms | 95% ms | 形状の GPU メモリ MB".into());
    for (segments, instances) in [(48, 100), (512, 4), (512, 20), (512, 40)] {
        let mesh = Primitive::Sphere { radius: 0.5, segments }.build()?;
        let model = Model {
            parts: vec![Part {
                name: "球".into(),
                parent: None,
                object: None,
                mesh,
                material: Material::default(),
                textures: Default::default(),
            }],
            warnings: vec![],
        };
        let (s, ms) = h.benchmark(&model, instances, [1920, 1080], 120)?;
        out.push(format!(
            "{} | {instances} | {:.2} | {:.2} | {:.1}",
            s.triangles,
            ms[ms.len() / 2],
            ms[ms.len() * 95 / 100],
            s.geometry_bytes as f64 / 1048576.0
        ));
    }
    let mesh = Primitive::Sphere { radius: 0.5, segments: 512 }.build()?;
    let model = Model {
        parts: vec![Part {
            name: "球".into(),
            parent: None,
            object: None,
            mesh,
            material: Material::default(),
            textures: Default::default(),
        }],
        warnings: vec![],
    };
    let t = std::time::Instant::now();
    let m = measure(&model);
    out.push(format!("計測と検証: 三角形 {} を {:.1} ms (CPU 1 スレッド)", m.triangles, t.elapsed().as_secs_f64() * 1000.0));
    Ok(out.join("\n"))
}

/// 保存してある世界を、視点を回しながら描いて測る。窓への表示は含まない。
pub fn bench_world(kai: &Kai, project: &str, world: &str) -> Result<String> {
    use kai_core::world::{Quality, WorldRequest};
    let h = Headless::default();
    let store = kai.open_project(project)?;
    let (_, s, _) = kai.world(&store, world)?;
    let t = std::time::Instant::now();
    let frame = kai.frame(&store, &s, None)?;
    let first = t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    kai.frame(&store, &s, None)?;
    let again = t.elapsed().as_secs_f64() * 1000.0;
    let mut out = vec![
        format!("GPU: {} / 1920x1080 / 4x MSAA / 各 120 枚 (1 枚ごとに 0.7 度回す)", h.adapter()?),
        format!("世界「{}」: 配置 {} / 用意 {first:.0} ms (2 回目 {again:.1} ms)", s.name, frame.instances),
        "画質 | 視野の中 | 見える三角形 | 全パスの三角形 | 描画命令 | CPU 中央値 | GPU 中央値 | GPU 95% | 全体 中央値 | 全体 95% | モデルの GPU メモリ MB".into(),
    ];
    let view = s.camera(None)?.view(None, s.environment.exposure_ev);
    for (q, name) in [(Quality::Draft, "下書き"), (Quality::Standard, "標準"), (Quality::High, "高品質")] {
        let (stats, ms, problems) =
            h.benchmark_world(&WorldRequest { frame: &frame, view, width: 1920, height: 1080, quality: q, linear: false }, 120)?;
        let at = |k: usize, p: usize| {
            let mut v: Vec<f64> = ms.iter().map(|m| m[k]).collect();
            v.sort_by(f64::total_cmp);
            v[(v.len() * p / 100).min(v.len() - 1)]
        };
        out.push(format!(
            "{name} | {} | {} | {} | {} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.0}",
            stats.visible,
            stats.triangles,
            stats.submitted,
            stats.draws,
            at(0, 50),
            at(1, 50),
            at(1, 95),
            at(2, 50),
            at(2, 95),
            stats.geometry_bytes as f64 / 1048576.0
        ));
        out.extend(problems);
    }
    if let Some(m) = kai_core::process::own_memory() {
        out.push(format!("界の RAM: {} MB", m >> 20));
    }
    Ok(out.join("\n"))
}
