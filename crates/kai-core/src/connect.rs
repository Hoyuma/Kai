//! AI アプリに登録する設定の文字。見せるだけで、利用者の設定ファイルには書き込まない (CONTRACTS §14)。

use crate::relocate::is_standard;
use crate::{KaiError, Result};
use std::path::Path;

/// `exe` は kai-cli の場所。既定の置き場なら設定に書かず、決める所を 1 つにする。
pub fn config(client: &str, exe: &Path, workspace: &Path) -> Result<String> {
    let exe = exe.to_string_lossy().into_owned();
    let mut args = Vec::new();
    if !is_standard(workspace) {
        args.extend(["--workspace".to_string(), workspace.to_string_lossy().into_owned()]);
    }
    args.push("mcp".into());
    match client {
        "claude" => {
            let v = serde_json::json!({"mcpServers": {"kai": {"type": "stdio", "command": exe, "args": args}}});
            Ok(serde_json::to_string_pretty(&v).expect("json"))
        }
        // TOML のリテラル文字列 ('...') なら \ をそのまま書ける
        "codex" if !exe.contains('\'') && !args.iter().any(|a| a.contains('\'')) => {
            let args: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
            Ok(format!(
                "[mcp_servers.kai]\ncommand = '{exe}'\nargs = [{}]\nstartup_timeout_sec = 20\ntool_timeout_sec = 120",
                args.join(", ")
            ))
        }
        "codex" => Err(KaiError::invalid("パスに ' が含まれるため設定を作れません")),
        _ => Err(KaiError::invalid("claude か codex を指定してください")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_standard_place_is_left_out_of_the_settings() {
        let exe = Path::new(r"C:\x\kai-cli.exe");
        let standard = crate::relocate::standard_workspace();
        assert!(config("codex", exe, &standard).unwrap().contains("args = ['mcp']"));
        assert!(config("codex", exe, Path::new(r"D:\w")).unwrap().contains(r"args = ['--workspace', 'D:\w', 'mcp']"));
        let v: serde_json::Value = serde_json::from_str(&config("claude", exe, &standard).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["kai"]["args"], serde_json::json!(["mcp"]));
        assert!(config("codex", Path::new("C:\\a'b\\kai-cli.exe"), &standard).is_err());
    }
}
