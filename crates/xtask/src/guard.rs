//! Architecture Guard。依存の向きと、外部プロセス・通信・保存への経路を検査する。

use std::path::{Path, PathBuf};

pub struct Rule {
    pub id: &'static str,
    pub title: &'static str,
}

pub const RULES: [Rule; 10] = [
    Rule { id: "AG-DEP-01", title: "クレートの依存は ADR 0002 の向きだけ" },
    Rule { id: "AG-NET-01", title: "通信は crates/kai-net の WinHTTP だけ。HTTP のクレートとソケットは置かない" },
    Rule { id: "AG-PROC-01", title: "外部プロセスの起動は kai-core/src/process.rs だけ" },
    Rule { id: "AG-UI-01", title: "UI・CLI・描画は保存を直接書き換えず Application Service を通す" },
    Rule { id: "AG-GEOM-01", title: "形状エンジンはファイル・プロセス・GPU を知らない" },
    Rule {
        id: "AG-UE-01", title: "UE の固定取り込みスクリプトは通信・任意実行・既存地図の上書きをしない"
    },
    Rule { id: "AG-PY-01", title: "Blender で動くのは界のワーカーだけで、任意のコードを実行しない" },
    Rule { id: "AG-LOG-01", title: "コアは標準出力・標準エラーへ書かない" },
    Rule {
        id: "AG-GPU-01", title: "GPU を開くのは kai-render の共有の口と、画面の試験の共有だけ。同時に何度も開け閉めすると止まる"
    },
    Rule { id: "AG-TEST-01", title: "ignore できるのは理由が e2e で始まるテストだけ" },
];

const ALLOWED: [(&str, &[&str]); 9] = [
    ("kai-geom", &[]),
    ("kai-core", &["kai-geom"]),
    ("kai-render", &["kai-core", "kai-geom"]),
    ("kai-flow", &["kai-core", "kai-geom"]),
    ("kai-net", &["kai-core"]),
    ("kai-app", &["kai-core", "kai-geom", "kai-render", "kai-flow", "kai-net"]),
    ("kai-cli", &["kai-core", "kai-geom", "kai-render", "kai-flow", "kai-net"]),
    ("kai-testkit", &["kai-core"]),
    ("xtask", &[]),
];

const NET_CRATES: [&str; 14] = [
    "reqwest",
    "ureq",
    "hyper",
    "curl",
    "isahc",
    "surf",
    "attohttpc",
    "tungstenite",
    "quinn",
    "tonic",
    "axum",
    "actix-web",
    "tokio",
    "socket2",
];

pub fn run(root: &Path) -> Result<String, String> {
    let mut bad = Vec::new();
    let mut n = 0;
    for f in files(&root.join("crates")) {
        let rel = f.strip_prefix(root).expect("inside").to_string_lossy().replace('\\', "/");
        if rel.starts_with("crates/xtask/") && !rel.ends_with("Cargo.toml") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        n += 1;
        bad.extend(check(&rel, &text));
    }
    let adapter = "adapters/unreal/kai_import.py";
    if !root.join(adapter).is_file() {
        bad.push(format!("AG-UE-01 {adapter} がありません"));
    }
    for f in files(&root.join("adapters/unreal")) {
        let rel = f.strip_prefix(root).expect("inside").to_string_lossy().replace('\\', "/");
        match std::fs::read_to_string(&f) {
            Ok(text) => {
                n += 1;
                bad.extend(check(&rel, &text));
            }
            Err(_) => bad.push(format!("AG-UE-01 {rel} を読み取れません")),
        }
    }
    if n < 20 {
        bad.push(format!("検査したファイルが {n} 件しかありません"));
    }
    if bad.is_empty() { Ok(format!("{} ルール、{n} ファイル", RULES.len())) } else { Err(bad.join("\n")) }
}

pub fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| ["rs", "toml", "py", "wgsl"].iter().any(|k| x == *k)) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// 行コメントと、末尾の `#[cfg(test)]` 以降を除く。
fn code(text: &str) -> String {
    uncommented(text.split("#[cfg(test)]").next().unwrap_or(""))
}

fn uncommented(text: &str) -> String {
    text.lines().map(|l| if l.trim_start().starts_with("//") { "" } else { l }).collect::<Vec<_>>().join("\n")
}

pub fn check(rel: &str, text: &str) -> Vec<String> {
    let mut bad = Vec::new();
    let mut hit = |rule: &str, what: &str| {
        let title = RULES.iter().find(|r| r.id == rule).expect("rule").title;
        bad.push(format!("{rule} {rel}: {what} — {title}"));
    };
    let mut parts = rel.split('/').skip(1);
    let (krate, area) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    if rel.ends_with("Cargo.toml") {
        let Some((_, ok)) = ALLOWED.iter().find(|(k, _)| *k == krate) else {
            hit("AG-DEP-01", "未登録のクレート");
            return bad;
        };
        let mut section = "";
        for l in text.lines() {
            let l = l.trim();
            if l.starts_with('[') {
                section = l;
            }
            let name = l.split(['.', '=', ' ']).next().unwrap_or("");
            if NET_CRATES.contains(&name) {
                hit("AG-NET-01", name);
            }
            if !section.contains("dev-dependencies") && name.starts_with("kai-") && l.contains("workspace") && !ok.contains(&name) {
                hit("AG-DEP-01", name);
            }
        }
        return bad;
    }
    if rel.starts_with("adapters/unreal/") {
        if rel != "adapters/unreal/kai_import.py" {
            hit("AG-UE-01", "未登録のファイル");
        }
        let compact: String = text.split_whitespace().collect();
        for token in [
            "exec(",
            "eval(",
            "subprocess",
            "socket",
            "urllib",
            "requests",
            "os.system",
            "__import__",
            "importlib",
            "execute_console_command",
            "replace_existing=True",
            "save_all_dirty_levels",
        ] {
            if compact.contains(token) {
                hit("AG-UE-01", token);
            }
        }
        return bad;
    }
    if rel.ends_with(".py") {
        if rel != "crates/kai-core/worker/kai_worker.py" {
            hit("AG-PY-01", "登録していない Python");
        }
        for t in ["exec(", "eval(", "subprocess", "socket", "urllib", "os.system", "__import__", "importlib", "use_scripts=True"] {
            if text.contains(t) {
                hit("AG-PY-01", t);
            }
        }
        return bad;
    }
    if !rel.ends_with(".rs") {
        return bad;
    }
    for l in text.lines().filter(|l| l.trim_start().starts_with("#[ignore")) {
        if !l.contains("= \"e2e") {
            hit("AG-TEST-01", l.trim());
        }
    }
    if rel == "crates/kai-core/src/blender.rs" {
        for t in ["--disable-autoexec", "--factory-startup", "--offline-mode"] {
            if !text.contains(t) {
                hit("AG-PY-01", &format!("{t} がない"));
            }
        }
    }
    // 固まるのは主に試験なので、GPU だけは試験のコードも見る
    if !["crates/kai-render/src/headless.rs", "crates/kai-app/src/ui_test.rs"].contains(&rel) {
        let all = uncommented(text);
        for w in ["wgpu::Instance", "request_adapter", "request_device"].iter().filter(|w| all.contains(**w)) {
            hit("AG-GPU-01", w);
        }
    }
    let c = code(text);
    let mut ban = |rule: &str, words: &[&str]| {
        for w in words.iter().filter(|w| c.contains(**w)) {
            hit(rule, w);
        }
    };
    if area != "src" || krate == "kai-testkit" {
        return bad;
    }
    ban("AG-NET-01", &["std::net", "TcpStream", "TcpListener", "UdpSocket", "WinSock", "WinInet"]);
    if krate != "kai-net" {
        ban("AG-NET-01", &["WinHttp"]);
    }
    if rel != "crates/kai-core/src/process.rs" {
        ban("AG-PROC-01", &["process::Command", "Command::new", "ShellExecute", "CreateProcess"]);
    }
    if ["kai-app", "kai-cli", "kai-render", "kai-flow"].contains(&krate) {
        ban(
            "AG-UI-01",
            &[
                "fs::write",
                "File::create",
                "fs::rename",
                "fs::remove",
                "fs::copy",
                "OpenOptions",
                ".begin()",
                "publish_revision",
                ".commit(",
            ],
        );
    }
    if krate == "kai-geom" {
        ban("AG-GEOM-01", &["std::fs", "std::process", "std::env::var", "wgpu", "File::"]);
    }
    if ["kai-core", "kai-geom", "kai-render", "kai-flow", "kai-net"].contains(&krate) {
        ban("AG-LOG-01", &["println!", "eprintln!", "print!(", "dbg!"]);
    }
    bad
}

#[cfg(test)]
mod tests {
    use super::*;

    // Integrity: INV-009, INV-010
    #[test]
    fn the_repository_passes() {
        let root = crate::workspace();
        run(&root).unwrap();
    }

    // Integrity: INV-008
    #[test]
    fn the_gate_checks_the_nearest_worktree_even_when_it_is_broken() {
        let dir = std::env::temp_dir().join(format!("kai-guard-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let nested = dir.join("nested");
        for root in [&dir, &nested] {
            std::fs::create_dir_all(root.join("crates/xtask")).unwrap();
            std::fs::write(root.join("Cargo.toml"), "[workspace]").unwrap();
            std::fs::write(root.join("crates/xtask/Cargo.toml"), "[package]").unwrap();
        }
        let start = nested.join("crates/xtask");
        let root = crate::workspace_at(&start).unwrap();
        assert_eq!(root, nested);
        assert!(run(root).is_err());
        assert!(crate::manifest::check(root).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_rule_finds_its_violation() {
        for (rule, file, text) in [
            ("AG-DEP-01", "crates/kai-geom/Cargo.toml", "[dependencies]\nkai-core.workspace = true"),
            ("AG-DEP-01", "crates/kai-new/Cargo.toml", ""),
            ("AG-NET-01", "crates/kai-core/Cargo.toml", "[dependencies]\nreqwest = \"1\""),
            ("AG-NET-01", "crates/kai-app/src/x.rs", "use std::net::TcpStream;"),
            ("AG-NET-01", "crates/kai-core/src/x.rs", "WinHttpOpen(a)"),
            ("AG-NET-01", "crates/kai-app/src/x.rs", "WinHttpOpen(a)"),
            ("AG-NET-01", "crates/kai-net/src/lib.rs", "use std::net::TcpStream;"),
            ("AG-NET-01", "crates/kai-net/Cargo.toml", "[dependencies]\nureq = \"3\""),
            ("AG-DEP-01", "crates/kai-core/Cargo.toml", "[dependencies]\nkai-net.workspace = true"),
            ("AG-LOG-01", "crates/kai-flow/src/lib.rs", "println!(\"{x}\")"),
            ("AG-UI-01", "crates/kai-flow/src/lib.rs", "std::fs::write(p, b)"),
            ("AG-LOG-01", "crates/kai-net/src/lib.rs", "println!(\"{key}\")"),
            ("AG-PROC-01", "crates/kai-app/src/x.rs", "std::process::Command::new(\"x\")"),
            ("AG-UI-01", "crates/kai-app/src/x.rs", "std::fs::write(p, b)"),
            ("AG-UI-01", "crates/kai-cli/src/x.rs", "store.begin()?"),
            ("AG-GEOM-01", "crates/kai-geom/src/x.rs", "std::fs::read(p)"),
            ("AG-UE-01", "adapters/unreal/untrusted.py", ""),
            ("AG-UE-01", "adapters/unreal/kai_import.py", "exec (source)"),
            ("AG-UE-01", "adapters/unreal/kai_import.py", "replace_existing = True"),
            ("AG-PY-01", "crates/kai-core/worker/other.py", ""),
            ("AG-PY-01", "crates/kai-core/worker/kai_worker.py", "exec(req['code'])"),
            ("AG-PY-01", "crates/kai-core/src/blender.rs", "\"--background\""),
            ("AG-LOG-01", "crates/kai-core/src/x.rs", "println!(\"{prompt}\")"),
            ("AG-GPU-01", "crates/kai-flow/src/lib.rs", "wgpu::Instance::new(d)"),
            ("AG-GPU-01", "crates/kai-flow/src/lib.rs", "fn a() {}\n#[cfg(test)]\nmod tests { fn t() { wgpu::Instance::new(d); } }"),
            ("AG-GPU-01", "crates/kai-cli/tests/it/x.rs", "adapter.request_device(&d)"),
            ("AG-TEST-01", "crates/kai-core/tests/it/x.rs", "#[ignore]"),
            ("AG-TEST-01", "crates/kai-core/tests/it/x.rs", "#[ignore = \"flaky\"]"),
        ] {
            assert!(check(file, text).iter().any(|v| v.starts_with(rule)), "{rule} {file}");
        }
    }

    #[test]
    fn legitimate_code_passes() {
        for (file, text) in [
            ("crates/kai-app/Cargo.toml", "[dependencies]\nkai-core.workspace = true\nkai-render.workspace = true"),
            ("crates/kai-core/src/process.rs", "Command::new(exe)"),
            ("crates/kai-net/src/lib.rs", "WinHttpOpen(a)"),
            ("crates/kai-core/src/store.rs", "fs::rename(a, b)"),
            ("crates/kai-render/src/headless.rs", "wgpu::Instance::new(d)"),
            ("crates/kai-app/src/x.rs", "// std::fs::write は使わない\nstd::fs::read(font)"),
            ("crates/kai-cli/tests/it/x.rs", "#[ignore = \"e2e: Blender\"]\nCommand::new(x)"),
        ] {
            assert_eq!(check(file, text), Vec::<String>::new(), "{file}");
        }
    }
}
