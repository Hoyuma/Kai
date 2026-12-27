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
            parts: vec![Part { name: "球".into(), parent: None, object: None, mesh, material: Material::default() }],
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
        parts: vec![Part { name: "球".into(), parent: None, object: None, mesh, material: Material::default() }],
        warnings: vec![],
    };
    let t = std::time::Instant::now();
    let m = measure(&model);
    out.push(format!("計測と検証: 三角形 {} を {:.1} ms (CPU 1 スレッド)", m.triangles, t.elapsed().as_secs_f64() * 1000.0));
    Ok(out.join("\n"))
}
