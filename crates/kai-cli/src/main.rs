//! 界のコマンドラインと MCP サーバー。処理は持たず、kai-core を呼ぶだけにする (INV-009)。

mod mcp;
mod setup;

use kai_core::service::{ImportParams, Imported, JobOptions, default_workspace};
use kai_core::{Edit, Kai, KaiError, Result, tools};
use kai_flow::GpuFlow;
use kai_render::Headless;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const HELP: &str = "界 - kai - コマンドライン

使い方: kai-cli [--workspace <フォルダ>] <コマンド>

  mcp                          MCP サーバーを標準入出力で動かす (AI クライアントが起動する)
  mcp-config claude|codex      接続設定を表示する。ファイルは書き換えない
  doctor                       GPU・Blender・保存先を確認する
  bench                        界のレンダラーの速さを、この PC で測る
  bench-world <プロジェクト> <世界の ID>
                               保存してある世界を描く速さを測る
  tools [--markdown]           ツールの一覧
  call <ツール> '<JSON>'       MCP と同じツールを 1 回呼ぶ (JSON の代わりに @ファイル も可)
  import <プロジェクト> <ファイル> [名前]
                               界の外の .glb / .blend を複製して取り込む

保存先の既定は KAI_WORKSPACE、無ければ <ユーザー>/KaiProjects";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut workspace = default_workspace();
    if let Some(i) = args.iter().position(|a| a == "--workspace") {
        if i + 1 >= args.len() {
            fail(&KaiError::invalid("--workspace にはフォルダが必要です"));
        }
        workspace = PathBuf::from(args.remove(i + 1));
        args.remove(i);
    }
    let workspace = std::path::absolute(&workspace).unwrap_or(workspace);
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let kai = |origin| {
        kai_net::attach(
            Kai::new(workspace.clone(), origin)
                .with_renderer(Arc::new(Headless::default()))
                .with_flow(Arc::new(GpuFlow(kai_render::shared_gpu))),
        )
    };
    let out = match a.as_slice() {
        ["mcp"] => {
            mcp::serve(kai("mcp"));
            return;
        }
        ["mcp-config", client] => setup::config(client, &workspace),
        ["doctor"] => setup::doctor(&kai("cli")),
        ["bench"] => setup::bench(),
        ["bench-world", project, world] => setup::bench_world(&kai("cli"), project, world),
        ["tools"] => Ok(tools::all().iter().map(|t| format!("{:24} {}", t.name, t.description)).collect::<Vec<_>>().join("\n")),
        ["tools", "--markdown"] => Ok(tools::markdown()),
        ["call", name] => call(&kai("cli"), name, "{}"),
        ["call", name, json] => call(&kai("cli"), name, json),
        ["import", project, file] => import(&kai("cli"), project, file, None),
        ["import", project, file, name] => import(&kai("cli"), project, file, Some(name.to_string())),
        _ => {
            println!("{HELP}");
            return;
        }
    };
    match out {
        Ok(s) => println!("{s}"),
        Err(e) => fail(&e),
    }
}

fn fail(e: &KaiError) -> ! {
    eprintln!("{}", json!({"error": e}));
    std::process::exit(1);
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).expect("json")
}

/// CLI は 1 回で終わるので、始めたジョブは終わるまで待つ。
fn finish(kai: &Kai, project: &str, v: Value) -> Result<Value> {
    match v["id"].as_str() {
        Some(id) if v["status"] == "queued" || v["status"] == "running" => {
            Ok(json!(kai.wait_job(&kai.open_project(project)?, id, Duration::from_secs(1300))?))
        }
        _ => Ok(v),
    }
}

fn call(kai: &Kai, name: &str, arg: &str) -> Result<String> {
    let text = match arg.strip_prefix('@') {
        Some(f) => std::fs::read_to_string(f)?,
        None => arg.to_string(),
    };
    let v: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| KaiError::invalid(format!("JSON を読めません: {e}")))?;
    let project = v["project"].as_str().unwrap_or("").to_string();
    let out = tools::call(kai, name, v)?.value;
    // 状態の確認や中止で、ほかのプロセスのジョブを待ち続けない
    let v = if name.starts_with("job_") && name != "job_retry" { out } else { finish(kai, &project, out)? };
    Ok(pretty(&v))
}

fn import(kai: &Kai, project: &str, file: &str, name: Option<String>) -> Result<String> {
    let store = kai.open_project(project)?;
    let path = kai.copy_into_imports(&store, &PathBuf::from(file))?;
    let edit = Edit { label: "取り込み".into(), origin: kai.origin.into(), ..Default::default() };
    let v = match kai.import(
        &store,
        &edit,
        ImportParams { path, source_path: None, solid_path: None, made_with: None, name, asset_id: None, prompt: None, note: None },
        JobOptions::default(),
    )? {
        Imported::Done(c) => json!(c),
        Imported::Job(j) => finish(kai, project, json!(j))?,
    };
    Ok(pretty(&v))
}
