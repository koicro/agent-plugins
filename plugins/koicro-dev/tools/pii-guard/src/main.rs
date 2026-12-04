//! Claude Code の hook として動く。`pii-guard pre` は PreToolUse、`pii-guard post` は PostToolUse の入力を
//! 標準入力から受け取る。判定できないときは、通さずに止める(exit 2)。

use pii_guard::{config::Config, detect, shell, sql};
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;
use std::process::exit;

const GUIDE: &str = "個人情報が Claude のコンテキストに入らない形で調べ直す。\
個人情報の列を返す SQL は、実行せずに利用者へ提示し、利用者が実行する。\
結果を共有してもらうときは、個人情報の列を除いてもらう。";

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        fail("標準入力を読めない");
    }
    let v: Value = match serde_json::from_str(&input) {
        Ok(v) => v,
        Err(e) => fail(&format!("hook の入力が JSON ではない ({e})")),
    };
    match mode.as_str() {
        "pre" => pre(&v),
        "post" => post(&v),
        _ => fail("使い方 pii-guard pre|post (標準入力に hook の JSON)"),
    }
}

fn fail(msg: &str) -> ! {
    eprintln!("pii-guard {msg}");
    exit(2);
}

fn bash_command(v: &Value) -> Option<&str> {
    if v["tool_name"].as_str() != Some("Bash") {
        return None;
    }
    v["tool_input"]["command"].as_str()
}

fn project_dir(v: &Value) -> PathBuf {
    std::env::var_os("CLAUDE_PROJECT_DIR")
        .map(PathBuf::from)
        .or_else(|| v["cwd"].as_str().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn pre(v: &Value) {
    let Some(cmd) = bash_command(v) else { return };
    if !shell::mentions_db_client(cmd) {
        return;
    }
    let cfg = match Config::load(&project_dir(v)) {
        Ok(c) => c,
        Err(e) => return deny(&[format!("設定を読めないため止める ({e})")]),
    };
    let analysis = shell::analyze(cmd);
    let mut reasons: Vec<String> = analysis.problems.clone();
    for (dialect, text) in &analysis.sqls {
        reasons.extend(sql::check(text, *dialect, &cfg));
    }
    let mut kinds: Vec<&str> = detect::find(cmd).iter().map(|f| f.kind).collect();
    kinds.sort();
    kinds.dedup();
    for k in kinds {
        reasons.push(format!(
            "コマンドに個人情報や認証情報の形の値 ({k}) が含まれる。値を書かず、内部の ID かプレースホルダーを使う"
        ));
    }
    reasons.dedup();
    if !reasons.is_empty() {
        deny(&reasons);
    }
}

fn deny(reasons: &[String]) {
    let list: Vec<String> = reasons.iter().map(|r| format!("- {r}")).collect();
    let text = format!("pii-guard が実行を止めた。\n{}\n{GUIDE}", list.join("\n"));
    let out = json!({"hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": "deny",
        "permissionDecisionReason": text,
    }});
    println!("{out}");
}

fn post(v: &Value) {
    let Some(cmd) = bash_command(v) else { return };
    if !shell::mentions_db_client(cmd) {
        return;
    }
    let mut kinds: Vec<&'static str> = Vec::new();
    let mut redact = |s: &str| -> String {
        let (t, k) = detect::redact(s);
        for x in k {
            if !kinds.contains(&x) {
                kinds.push(x);
            }
        }
        t
    };
    let mut resp = v["tool_response"].clone();
    match &mut resp {
        Value::String(s) => *s = redact(s),
        Value::Object(m) => {
            for key in ["stdout", "stderr"] {
                if let Some(Value::String(s)) = m.get_mut(key) {
                    *s = redact(s);
                }
            }
        }
        _ => return,
    }
    if kinds.is_empty() {
        return;
    }
    let note = format!(
        "pii-guard が出力から {} の形の値を伏せ字にした。元の値が必要でも、Claude は取得しない。\
値が必要な作業は、SQL を利用者に提示して実行してもらう。",
        kinds.join("、")
    );
    let out = json!({"hookSpecificOutput": {
        "hookEventName": "PostToolUse",
        "updatedToolOutput": resp,
        "additionalContext": note,
    }});
    println!("{out}");
}
