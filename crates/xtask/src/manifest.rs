//! 不変条件の ID と、守っているテスト・Guard の対応を検査する。

use crate::guard;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

const DOC: &str = "docs/contracts/invariants.md";
const MANIFEST: &str = "docs/contracts/integrity-manifest.json";

fn load(root: &Path) -> Result<(Value, String), String> {
    let m = std::fs::read_to_string(root.join(MANIFEST)).map_err(|e| format!("{MANIFEST}: {e}"))?;
    let d = std::fs::read_to_string(root.join(DOC)).map_err(|e| format!("{DOC}: {e}"))?;
    Ok((serde_json::from_str(&m).map_err(|e| format!("{MANIFEST}: {e}"))?, d))
}

pub fn check(root: &Path) -> Result<String, String> {
    let (m, doc) = load(root)?;
    let mut sources = HashMap::new();
    let notes = annotated(root, &mut sources);
    let errors = problems(&m, &doc, |f| sources.get(f).map(String::as_str), &notes);
    if errors.is_empty() {
        let list = m["invariants"].as_array().map_or(0, Vec::len);
        let open: Vec<&str> = m["invariants"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|i| i["status"] == "unverified")
            .filter_map(|i| i["id"].as_str())
            .collect();
        Ok(format!(
            "不変条件 {list} 件、登録テスト {} 件、未検証 {}",
            tests(&m, None).len(),
            if open.is_empty() { "なし".into() } else { open.join(", ") }
        ))
    } else {
        Err(errors.join("\n"))
    }
}

/// ソースに書かれた `// Integrity:` の注記 (ファイル, ID, テスト名)。
fn annotated(root: &Path, sources: &mut HashMap<String, String>) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for f in guard::files(&root.join("crates")).into_iter().filter(|f| f.extension().is_some_and(|e| e == "rs")) {
        let rel = f.strip_prefix(root).expect("inside").to_string_lossy().replace('\\', "/");
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        out.extend(annotations(&text).into_iter().map(|(id, t)| (rel.clone(), id, t)));
        sources.insert(rel, text);
    }
    out
}

fn annotations(text: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let Some(ids) = l.strip_prefix("// Integrity: ") else { continue };
        let name = lines[i + 1..].iter().find_map(|l| l.strip_prefix("fn ")).and_then(|l| l.split('(').next()).unwrap_or("");
        out.extend(ids.split(',').map(|id| (id.trim().to_string(), name.to_string())));
    }
    out
}

fn tests<'a>(m: &'a Value, layer: Option<&str>) -> BTreeSet<(&'a str, &'a str)> {
    let all = m["invariants"].as_array().into_iter().flatten().flat_map(|i| i["enforcedBy"].as_array().into_iter().flatten());
    all.filter(|e| layer.is_none_or(|l| e["layer"].as_str().unwrap_or("auto") == l))
        .filter_map(|e| Some((e["file"].as_str()?, e["test"].as_str()?)))
        .collect()
}

fn problems<'a>(m: &Value, doc: &str, read: impl Fn(&str) -> Option<&'a str>, notes: &[(String, String, String)]) -> Vec<String> {
    let mut bad = Vec::new();
    let in_doc: Vec<&str> = doc
        .lines()
        .filter_map(|l| l.strip_prefix("### "))
        .filter_map(|l| l.split([' ', ':']).next())
        .filter(|i| i.starts_with("INV-"))
        .collect();
    let empty = vec![];
    let list = m["invariants"].as_array().unwrap_or(&empty);
    if list.is_empty() {
        bad.push("不変条件が 1 件もありません".into());
    }
    let retired: Vec<&str> = m["retired"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut seen = HashSet::new();
    for inv in list {
        let id = inv["id"].as_str().unwrap_or("");
        if id.len() != 7 || !id.starts_with("INV-") || !id[4..].bytes().all(|b| b.is_ascii_digit()) {
            bad.push(format!("ID の形式が不正です: {id:?}"));
        }
        if !seen.insert(id) {
            bad.push(format!("{id}: ID が重複しています"));
        }
        if retired.contains(&id) {
            bad.push(format!("{id}: 廃止した ID は再利用できません"));
        }
        if in_doc.iter().filter(|d| **d == id).count() != 1 {
            bad.push(format!("{id}: {DOC} の見出しと 1 対 1 ではありません"));
        }
        let by = inv["enforcedBy"].as_array().unwrap_or(&empty);
        match inv["status"].as_str() {
            Some("enforced") if by.is_empty() => bad.push(format!("{id}: 守るテストも Guard もないのに enforced です")),
            Some("enforced") => {}
            Some("unverified") if by.is_empty() => {}
            Some("unverified") => bad.push(format!("{id}: テストがあるなら enforced にしてください")),
            _ => bad.push(format!("{id}: status は enforced か unverified です")),
        }
        for e in by {
            if let Some(g) = e["guard"].as_str() {
                if !guard::RULES.iter().any(|r| r.id == g) {
                    bad.push(format!("{id}: Guard {g} は存在しません"));
                }
                continue;
            }
            let (Some(file), Some(test)) = (e["file"].as_str(), e["test"].as_str()) else {
                bad.push(format!("{id}: enforcedBy には guard か file と test が必要です"));
                continue;
            };
            let Some(src) = read(file) else {
                bad.push(format!("{id}: {file} がありません"));
                continue;
            };
            let lines: Vec<&str> = src.lines().map(str::trim).collect();
            let prefix = format!("fn {test}(");
            let Some(at) = lines.iter().position(|l| l.starts_with(&prefix)) else {
                bad.push(format!("{id}: {file} に {test} がありません"));
                continue;
            };
            let head = &lines[at.saturating_sub(5)..at];
            if !head.contains(&"#[test]") {
                bad.push(format!("{id}: {test} に #[test] がありません"));
            }
            let ignored = head.iter().any(|l| l.starts_with("#[ignore"));
            if ignored != (e["layer"] == "e2e") {
                bad.push(format!("{id}: {test} の ignore と layer が食い違っています"));
            }
            if !notes.iter().any(|(f, i, t)| f == file && i == id && t == test) {
                bad.push(format!("{id}: {test} の直前に // Integrity: {id} の注記がありません"));
            }
        }
    }
    for d in in_doc.iter().filter(|d| !seen.contains(**d) && !retired.contains(*d)) {
        bad.push(format!("{d}: 文書にありますが manifest にありません"));
    }
    for (f, i, t) in notes {
        let known = list
            .iter()
            .filter(|v| v["id"] == i.as_str())
            .flat_map(|v| v["enforcedBy"].as_array().unwrap_or(&empty))
            .any(|e| e["file"] == f.as_str() && e["test"] == t.as_str());
        if !known {
            bad.push(format!("{i}: {f} の {t} に注記がありますが manifest にありません"));
        }
    }
    bad
}

/// 登録したテストが、コンパイルされ、実行され、合格したことを出力から確かめる。
pub fn check_ran(root: &Path, output: &str, layer: &str) -> Result<String, String> {
    ran(&tests(&load(root)?.0, Some(layer)), output)
}

fn ran(want: &BTreeSet<(&str, &str)>, output: &str) -> Result<String, String> {
    let ok: Vec<&str> = output.lines().filter_map(|l| l.trim().strip_prefix("test ")?.strip_suffix(" ... ok")).collect();
    if ok.is_empty() || want.is_empty() {
        return Err("テストが 1 件も実行されていません".into());
    }
    let missing: Vec<String> = want
        .iter()
        .filter(|(f, t)| {
            // src/world/lens.rs は world::lens。別の階層の同名テストを数えない。
            let module = f
                .split_once("/src/")
                .map_or_else(|| f.rsplit('/').next().unwrap_or(""), |(_, path)| path)
                .trim_end_matches(".rs")
                .trim_end_matches("/mod")
                .replace('/', "::");
            let full = [format!("{module}::{t}"), format!("{module}::tests::{t}")];
            !ok.iter().any(|o| full.iter().any(|x| x == o))
        })
        .map(|(f, t)| format!("登録したテストが実行されていません: {f} :: {t}"))
        .collect();
    if missing.is_empty() {
        Ok(format!("{} 件合格。登録テスト {} 件はすべて実行済み", ok.len(), want.len()))
    } else {
        Err(missing.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SRC: &str = "// Integrity: INV-001\n#[test]\nfn keeps() {\n}\n#[test]\n#[ignore = \"e2e\"]\nfn skipped() {}\n";

    fn run(m: Value, doc: &str) -> String {
        let notes: Vec<_> = annotations(SRC).into_iter().map(|(i, t)| ("a.rs".to_string(), i, t)).collect();
        problems(&m, doc, |f| (f == "a.rs").then_some(SRC), &notes).join("\n")
    }
    fn one(by: Value) -> Value {
        json!({"retired": ["INV-009"], "invariants": [{"id": "INV-001", "status": "enforced", "enforcedBy": by}]})
    }

    #[test]
    fn a_correct_manifest_passes() {
        assert_eq!(run(one(json!([{"file": "a.rs", "test": "keeps"}])), "### INV-001 x"), "");
    }

    // Integrity: INV-008
    #[test]
    fn broken_links_are_found() {
        let doc = "### INV-001 x";
        let good = json!({"file": "a.rs", "test": "keeps"});
        assert!(run(one(json!([good, {"file": "a.rs", "test": "gone"}])), doc).contains("gone がありません"));
        assert!(run(one(json!([good, {"file": "b.rs", "test": "x"}])), doc).contains("b.rs がありません"));
        assert!(run(one(json!([good, {"guard": "AG-NONE-01"}])), doc).contains("存在しません"));
        assert!(run(one(json!([good, {"file": "a.rs", "test": "skipped"}])), doc).contains("食い違って"));
        assert!(run(one(json!([])), doc).contains("enforced です"));
        assert!(run(one(json!([good])), "### INV-001 x\n### INV-002 y").contains("INV-002: 文書に"));
        assert!(run(one(json!([good])), "").contains("1 対 1"));
        let mut reused = one(json!([good]));
        reused["retired"] = json!(["INV-001"]);
        assert!(run(reused, doc).contains("再利用"));
    }

    // Integrity: INV-008
    #[test]
    fn zero_or_missing_runs_are_failures() {
        let want = BTreeSet::from([("crates/x/tests/it/jobs.rs", "a")]);
        assert!(ran(&want, "running 0 tests").is_err());
        assert!(ran(&want, "test jobs::b ... ok").is_err());
        assert!(ran(&want, "test jobs::a ... ignored").is_err());
        assert!(ran(&want, "test jobs::a ... FAILED\ntest jobs::b ... ok").is_err());
        assert!(ran(&want, "test jobs::a ... ok").is_ok());
        assert!(ran(&BTreeSet::new(), "test jobs::a ... ok").is_err());
        let nested = BTreeSet::from([("crates/x/src/world/lens.rs", "a")]);
        assert!(ran(&nested, "test lens::tests::a ... ok").is_err());
        assert!(ran(&nested, "test other::lens::tests::a ... ok").is_err());
        assert!(ran(&nested, "test world::lens::tests::a ... ok").is_ok());
    }
}
