//! MCP の stdio サーバー (ADR 0005)。改行区切りの JSON-RPC 2.0。

use kai_core::{Kai, tools};
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_MESSAGE: u64 = 16 * 1024 * 1024;
const MAX_PARALLEL: usize = 16;

const INSTRUCTIONS: &str = "界は 3D 制作・研究アプリ。単位は m、Y が上。\
まず project_list か project_create、次に scene_inspect で generation と ID を確認する。\
値を変えるツールには、見た generation を base_generation として渡す。conflict が返ったら、読み直して人の編集を尊重してからやり直す。\
Blender のジョブは wait_seconds を付けて待つか、job_status で終わるまで確認する。succeeded でも verification が pass でなければ、checks の内容を人に伝える。\
寸法精度の要る部品は solidcraft_generate、自由な形や材質は blender_generate を使う。\
既存モデルの修正は asset_id を渡す。元の版は残る。仕上がりは preview_capture で確かめられる。";

pub fn serve(kai: Kai) {
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let busy = Arc::new(AtomicUsize::new(0));
    let send = |out: &Mutex<std::io::Stdout>, v: Value| {
        let mut o = out.lock().unwrap();
        let _ = writeln!(o, "{v}").and_then(|()| o.flush());
    };
    let mut input = std::io::stdin().lock();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match input.by_ref().take(MAX_MESSAGE).read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) if n as u64 == MAX_MESSAGE => {
                send(&out, error(Value::Null, -32600, "メッセージが大きすぎます"));
                break;
            }
            Ok(_) => {}
        }
        if buf.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Ok(msg) = serde_json::from_slice::<Value>(&buf) else {
            send(&out, error(Value::Null, -32700, "JSON を読めません"));
            continue;
        };
        let Some(id) = msg.get("id").filter(|i| i.is_string() || i.is_number()).cloned() else {
            // 通知には返事をしない
            if !msg.is_object() {
                send(&out, error(Value::Null, -32600, "JSON-RPC のメッセージではありません"));
            }
            continue;
        };
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        match msg["method"].as_str() {
            Some("initialize") => {
                let asked = params["protocolVersion"].as_str().unwrap_or("");
                let version = VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]);
                send(
                    &out,
                    ok(
                        id,
                        json!({"protocolVersion": version, "capabilities": {"tools": {}},
                    "serverInfo": {"name": "kai", "title": "界", "version": env!("CARGO_PKG_VERSION")}, "instructions": INSTRUCTIONS}),
                    ),
                );
            }
            Some("ping") => send(&out, ok(id, json!({}))),
            Some("tools/list") => {
                let list: Vec<Value> = tools::all()
                    .into_iter()
                    .map(|t| {
                        json!({"name": t.name, "description": t.description, "inputSchema": t.schema,
                        "annotations": {"readOnlyHint": t.read_only, "destructiveHint": false, "openWorldHint": false}})
                    })
                    .collect();
                send(&out, ok(id, json!({"tools": list})));
            }
            Some("tools/call") => {
                if busy.fetch_add(1, Ordering::SeqCst) >= MAX_PARALLEL {
                    busy.fetch_sub(1, Ordering::SeqCst);
                    send(&out, error(id, -32000, "同時に処理できる数を超えました"));
                    continue;
                }
                // 待っている間も、中止や別の問い合わせを受け付ける
                let (kai, out, busy) = (kai.clone(), out.clone(), busy.clone());
                std::thread::spawn(move || {
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(&kai, &params)))
                        .unwrap_or_else(|_| tool_error("internal", "界の内部で問題が起きました"));
                    let mut o = out.lock().unwrap();
                    let _ = writeln!(o, "{}", ok(id, r)).and_then(|()| o.flush());
                    busy.fetch_sub(1, Ordering::SeqCst);
                });
            }
            _ => send(&out, error(id, -32601, "未対応のメソッドです")),
        }
    }
    kai.shutdown();
}

fn call(kai: &Kai, params: &Value) -> Value {
    let name = params["name"].as_str().unwrap_or("");
    let start = Instant::now();
    let result = tools::call(kai, name, params.get("arguments").cloned().unwrap_or(Value::Null));
    // 引数や作品の名前は残さない (INV-010)
    let known = if tools::all().iter().any(|t| t.name == name) { name } else { "(不明)" };
    eprintln!("kai-mcp {known} {} {} ms", result.as_ref().map_or_else(|e| e.code.as_str(), |_| "ok"), start.elapsed().as_millis());
    match result {
        Ok(o) => {
            let mut content = vec![json!({"type": "text", "text": o.value.to_string()})];
            if let Some(png) = o.png {
                content.push(json!({"type": "image", "data": base64(&png), "mimeType": "image/png"}));
            }
            json!({"content": content, "structuredContent": o.value, "isError": false})
        }
        Err(e) => tool_error(&e.code, &e.message),
    }
}

fn tool_error(code: &str, message: &str) -> Value {
    let v = json!({"error": {"code": code, "message": message}});
    json!({"content": [{"type": "text", "text": v.to_string()}], "structuredContent": v, "isError": true})
}
fn ok(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}
fn error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            o.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    o
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_vectors() {
        for (a, b) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(super::base64(a.as_bytes()), b);
        }
    }
}
