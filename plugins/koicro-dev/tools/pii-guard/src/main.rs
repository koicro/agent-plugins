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
    if mode == "run" {
        // hook の入力ではなく、実行するコマンドの標準入力をそのまま渡す
        run(std::env::args().nth(2));
    }
    if mode == "exec" {
        let args: Vec<String> = std::env::args().skip(2).collect();
        exec(&args);
    }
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
        // 接続先のホストや URL を誤って検出しないよう、値の形は SQL の中だけで探す
        let mut kinds: Vec<&str> = detect::find(text).iter().map(|f| f.kind).collect();
        kinds.sort();
        kinds.dedup();
        for k in kinds {
            reasons.push(format!(
                "SQL に個人情報や認証情報の形の値 ({k}) が含まれる。値を書かず、内部の ID かプレースホルダーを使う"
            ));
        }
    }
    reasons.dedup();
    if !reasons.is_empty() {
        return deny(&reasons);
    }
    // 呼び出しが shim を通るときは、コマンドを変えずに、shim が出力を伏せる(許可ルールがそのまま効く)。
    // 通らない形(絶対パス、sudo、ssh、コンテナ、PATH の変更)は、コマンドを包む
    if analysis.invoked && (analysis.needs_wrap || cmd.contains("PATH=")) {
        rewrite(v, cmd);
    }
}

/// 実行するコマンドを、出力を伏せ字にして返す `pii-guard run` で包む。
/// 失敗したコマンドの出力は PostToolUse の hook で置き換えられないため、実行の時点で伏せる。
fn rewrite(v: &Value, cmd: &str) {
    let Ok(exe) = std::env::current_exe() else {
        return deny(&["pii-guard の実行ファイルの場所を取得できないため止める".to_string()]);
    };
    let prefix = format!("{} run ", shell_quote(&exe.to_string_lossy()));
    if cmd.starts_with(&prefix) {
        return;
    }
    let mut input = v["tool_input"].clone();
    input["command"] = Value::String(format!("{prefix}{}", shell_quote(cmd)));
    let out = json!({"hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "updatedInput": input,
    }});
    println!("{out}");
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// `bash -c <command>` を実行し、標準出力と標準エラー出力の個人情報の形の値を伏せ字にして出す。
/// 終了コードはそのまま返す。出力は終了まで溜めてから出す。
fn run(command: Option<String>) -> ! {
    let Some(command) = command else {
        fail("使い方 pii-guard run <command>")
    };
    let out = std::process::Command::new("bash")
        .arg("-c")
        .arg(&command)
        .stdin(std::process::Stdio::inherit())
        .output()
        .or_else(|_| {
            std::process::Command::new("sh")
                .arg("-c")
                .arg(&command)
                .stdin(std::process::Stdio::inherit())
                .output()
        });
    let out = match out {
        Ok(o) => o,
        Err(e) => fail(&format!("コマンドを実行できない ({e})")),
    };
    finish(out)
}

/// 標準出力と標準エラー出力を伏せ字にして出し、終了コードをそのまま返す
fn finish(out: std::process::Output) -> ! {
    use std::io::Write;
    let (stdout, _) = detect::redact(&String::from_utf8_lossy(&out.stdout));
    let (stderr, _) = detect::redact(&String::from_utf8_lossy(&out.stderr));
    let _ = std::io::stdout().write_all(stdout.as_bytes());
    let _ = std::io::stderr().write_all(stderr.as_bytes());
    #[cfg(unix)]
    let signal = std::os::unix::process::ExitStatusExt::signal(&out.status);
    #[cfg(not(unix))]
    let signal: Option<i32> = None;
    exit(out.status.code().or(signal.map(|s| 128 + s)).unwrap_or(1));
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

/// `pii-guard exec <名前> [引数...]` PATH の中の、shim のディレクトリを除いた最初の `<名前>` を実行し、
/// 出力を伏せ字にして返す。`psql` などの shim から呼ばれる
fn exec(args: &[String]) -> ! {
    let Some((name, rest)) = args.split_first() else {
        fail("使い方 pii-guard exec <名前> [引数...]")
    };
    if name.contains('/') {
        fail("exec の名前にパスは指定できない");
    }
    let skip = std::env::var_os("PII_GUARD_SHIM_DIR").and_then(|d| std::fs::canonicalize(d).ok());
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path).find_map(|dir| {
        if skip.is_some() && std::fs::canonicalize(&dir).ok() == skip {
            return None;
        }
        let candidate = dir.join(name);
        is_executable(&candidate).then_some(candidate)
    });
    let Some(real) = found else {
        eprintln!("pii-guard {name}: command not found");
        exit(127);
    };
    match std::process::Command::new(&real)
        .args(rest)
        .stdin(std::process::Stdio::inherit())
        .output()
    {
        Ok(out) => finish(out),
        Err(e) => fail(&format!("{} を実行できない ({e})", real.display())),
    }
}

fn is_executable(p: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}
