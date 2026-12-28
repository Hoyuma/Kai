mod e2e;
mod golden;
mod mcp;
mod movie;

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// 実際の MCP サーバーを、AI クライアントと同じように標準入出力で使う。
pub struct Client {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next: u64,
}

impl Client {
    pub fn start(workspace: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_kai-cli"))
            .arg("--workspace")
            .arg(workspace)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let (tx, lines) = channel();
        std::thread::spawn(move || out.lines().map_while(Result::ok).for_each(|l| drop(tx.send(l))));
        let mut c = Self { stdin: child.stdin.take(), child, lines, next: 0 };
        let r = c.ask(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}),
        );
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        c.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        c
    }
    pub fn raw(&mut self, line: &str) {
        writeln!(self.stdin.as_mut().unwrap(), "{line}").unwrap();
    }
    pub fn send(&mut self, v: Value) {
        self.raw(&v.to_string());
    }
    pub fn read(&mut self) -> Value {
        serde_json::from_str(&self.lines.recv_timeout(Duration::from_secs(60)).expect("応答がありません"))
            .expect("標準出力に JSON 以外が出ています")
    }
    pub fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let r = self.read();
        assert_eq!(r["id"], id);
        r
    }
    /// ツールを呼び、(失敗か, 中身) を返す。
    pub fn tool(&mut self, name: &str, args: Value) -> (bool, Value) {
        let r = self.ask("tools/call", json!({"name": name, "arguments": args}))["result"].clone();
        assert_eq!(serde_json::from_str::<Value>(r["content"][0]["text"].as_str().unwrap()).unwrap(), r["structuredContent"]);
        (r["isError"] == true, r["structuredContent"].clone())
    }
    pub fn ok(&mut self, name: &str, args: Value) -> Value {
        let (e, v) = self.tool(name, args);
        assert!(!e, "{name}: {v}");
        v
    }
    /// 入力を閉じて終わるのを待ち、標準エラーを返す。
    pub fn close(mut self) -> String {
        drop(self.stdin.take());
        let mut s = String::new();
        std::io::Read::read_to_string(&mut self.child.stderr.take().unwrap(), &mut s).unwrap();
        assert!(self.child.wait().unwrap().success());
        s
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
mod world;
