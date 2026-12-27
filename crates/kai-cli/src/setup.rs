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
        "codex" if !exe.contains('\'') && !ws.contains('\'') => {
            Ok(format!("[mcp_servers.kai]\ncommand = '{exe}'\nargs = ['--workspace', '{ws}', 'mcp']\nstartup_timeout_sec = 20\ntool_timeout_sec = 120"))
        }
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
    ]
    .join("\n"))
}
