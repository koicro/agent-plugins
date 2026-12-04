use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

fn run(mode: &str, input: &Value, project_dir: Option<&std::path::Path>) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_pii-guard"));
    c.arg(mode)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c.env_remove("CLAUDE_PROJECT_DIR");
    if let Some(d) = project_dir {
        c.env("CLAUDE_PROJECT_DIR", d);
    }
    let mut child = c.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let o = child.wait_with_output().unwrap();
    (
        o.status.code().unwrap(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn pre_input(cmd: &str) -> Value {
    json!({"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":cmd},"cwd":"/nonexistent"})
}

fn denied(out: &str) -> Option<String> {
    let v: Value = serde_json::from_str(out).ok()?;
    let h = &v["hookSpecificOutput"];
    (h["permissionDecision"] == "deny")
        .then(|| h["permissionDecisionReason"].as_str().unwrap().to_string())
}

/// 書き換えられたコマンド(updatedInput.command)。書き換えがなければ None
fn rewritten(out: &str) -> Option<String> {
    let v: Value = serde_json::from_str(out).ok()?;
    v["hookSpecificOutput"]["updatedInput"]["command"]
        .as_str()
        .map(String::from)
}

#[test]
fn pre_leaves_shim_covered_calls_unchanged() {
    // PATH 先頭の shim を通る呼び出しは、コマンドを変えない(許可ルールがそのまま効く)
    for cmd in [
        "psql -c 'SELECT COUNT(*) FROM users'",
        "mysql -e 'SELECT status, COUNT(*) FROM orders GROUP BY status'",
        // 接続先のホストと URL は、個人情報として扱わない
        "psql -h 52.1.2.3 -U app -c 'select 1'",
        "psql postgresql://app:pw@db.corp.com/prod -c 'select 1'",
        "env PGHOST=h psql -c 'select 1'",
        "PGPASSWORD=x psql -c 'select 1'",
        "bash -c \"psql -c 'select 1'\"",
        "xargs psql -c 'select 1'",
        "find . -maxdepth 0 -exec psql -c 'select 1' {} +",
        "cat q.txt | psql -c 'select 1'",
    ] {
        let (code, out, err) = run("pre", &pre_input(cmd), None);
        assert_eq!((code, out.as_str()), (0, ""), "{cmd} {err}");
    }
}

#[test]
fn pre_ignores_other_commands() {
    for cmd in [
        "ls -la",
        "git status",
        "echo psql",
        "systemctl restart mysql",
        "docker restart mysql",
    ] {
        let (code, out, err) = run("pre", &pre_input(cmd), None);
        assert_eq!((code, out.as_str()), (0, ""), "{cmd} {err}");
    }
}

#[test]
fn pre_wraps_calls_that_bypass_the_shim() {
    for cmd in [
        "/usr/bin/psql -c 'select 1'",
        "sudo -u postgres psql -c 'select 1'",
        "PATH=/usr/bin psql -c 'select 1'",
        "ssh host psql -c 'select 1'",
        "ssh host \"psql -c 'select 1'\"",
        "docker exec -it db psql -c 'select 1'",
        "kubectl exec pod -- mysql -e 'select 1'",
        "sh -c \"docker exec db psql -c 'select 1'\"",
    ] {
        let (code, out, err) = run("pre", &pre_input(cmd), None);
        assert_eq!(code, 0, "{cmd} {err}");
        assert!(denied(&out).is_none(), "{cmd}");
        assert!(rewritten(&out).unwrap().contains(" run "), "{cmd}");
    }
}

#[test]
fn pre_keeps_the_other_tool_input_fields() {
    let input = json!({"tool_name":"Bash","tool_input":{"command":"/usr/bin/psql -c 'select 1'","description":"d","timeout":5000}});
    let (_, out, _) = run("pre", &input, None);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["hookSpecificOutput"]["updatedInput"]["description"], "d");
    assert_eq!(v["hookSpecificOutput"]["updatedInput"]["timeout"], 5000);
}

/// 書き換えたコマンドを実際に実行しても、出力が伏せ字になり、終了コードが保たれる(失敗したコマンドを含む)
#[test]
fn rewritten_command_redacts_output_and_keeps_the_exit_code() {
    let dir = std::env::temp_dir().join(format!("pii-guard-run-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let fake = dir.join("psql");
    std::fs::write(
        &fake,
        "#!/bin/sh\necho \"args: $*\"\necho 'ERROR: Key (email)=(taro@corp.co.jp) already exists.' >&2\nexit 3\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let (_, out, _) = run(
        "pre",
        &pre_input(&format!(
            "{d}/psql -c \"select 'it''s'\" 2>&1 >/dev/null; {d}/psql -c 'select 1'",
            d = dir.display()
        )),
        None,
    );
    // 先頭の呼び出しの出力を捨てても、書き換えは全体を包むので、2 つ目の結果の終了コードが返る
    let cmd = rewritten(&out).unwrap();
    let o = Command::new("bash")
        .arg("-c")
        .arg(&cmd)
        .env(
            "PATH",
            format!("{}:{}", dir.display(), std::env::var("PATH").unwrap()),
        )
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(
        stderr.contains("Key (email)=([REDACTED:email]) already exists."),
        "{stderr}"
    );
    assert!(!stderr.contains("taro@corp.co.jp"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn rewritten_command_preserves_quotes_in_the_original() {
    let dir = std::env::temp_dir().join(format!("pii-guard-q-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let fake = dir.join("psql");
    std::fs::write(&fake, "#!/bin/sh\nprintf '%s|' \"$@\"\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let (_, out, _) = run(
        "pre",
        &pre_input(&format!(
            "{}/psql -c \"select 'a b' as x\" -d prod",
            dir.display()
        )),
        None,
    );
    let o = Command::new("bash")
        .arg("-c")
        .arg(rewritten(&out).unwrap())
        .env(
            "PATH",
            format!("{}:{}", dir.display(), std::env::var("PATH").unwrap()),
        )
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        "-c|select 'a b' as x|-d|prod|"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn run_without_a_command_exits_2() {
    let o = Command::new(env!("CARGO_BIN_EXE_pii-guard"))
        .arg("run")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn pre_denies_with_a_reason_that_names_the_cause_but_not_the_value() {
    let cmd = "psql -c \"SELECT id FROM users WHERE email = 'taro@corp.co.jp' LIMIT 1\"";
    let (code, out, _) = run("pre", &pre_input(cmd), None);
    assert_eq!(code, 0);
    let reason = denied(&out).expect("deny");
    assert!(reason.contains("email"), "{reason}");
    assert!(!reason.contains("taro@corp.co.jp"), "{reason}");

    let (_, out, _) = run(
        "pre",
        &pre_input("psql -c 'SELECT * FROM users LIMIT 1'"),
        None,
    );
    assert!(denied(&out).unwrap().contains("SELECT *"));

    let (_, out, _) = run("pre", &pre_input("echo 'select 1' | psql"), None);
    assert!(denied(&out).is_some());

    let (_, out, _) = run(
        "pre",
        &pre_input("mysql -e 'SELECT email FROM users LIMIT 1'"),
        None,
    );
    assert!(denied(&out).unwrap().contains("`email`"));
}

#[test]
fn pre_ignores_other_tools() {
    let input = json!({"tool_name":"Read","tool_input":{"file_path":"psql.txt"}});
    assert_eq!(run("pre", &input, None), (0, String::new(), String::new()));
}

#[test]
fn pre_reads_project_config_and_fails_closed_on_a_broken_one() {
    let dir = std::env::temp_dir().join(format!("pii-guard-test-{}", std::process::id()));
    std::fs::create_dir_all(dir.join(".claude")).unwrap();
    let cfg = dir.join(".claude").join("pii-guard.json");

    std::fs::write(&cfg, r#"{"allow_columns":["name"]}"#).unwrap();
    let (_, out, _) = run(
        "pre",
        &pre_input("psql -c 'SELECT name FROM roles LIMIT 1'"),
        Some(&dir),
    );
    assert_eq!(out, "");

    std::fs::write(&cfg, "{ broken").unwrap();
    let (_, out, _) = run("pre", &pre_input("psql -c 'SELECT 1'"), Some(&dir));
    assert!(denied(&out).unwrap().contains("設定"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn malformed_input_exits_2() {
    let mut c = Command::new(env!("CARGO_BIN_EXE_pii-guard"));
    c.arg("pre")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"not json").unwrap();
    assert_eq!(child.wait_with_output().unwrap().status.code(), Some(2));
    let (code, _, _) = run("bogus", &json!({}), None);
    assert_eq!(code, 2);
}

#[test]
fn post_redacts_strong_values_and_keeps_the_response_shape() {
    let input = json!({
        "tool_name":"Bash",
        "tool_input":{"command":"psql -c 'SELECT COUNT(*) FROM users'"},
        "tool_response":{"stdout":"contact: taro@corp.co.jp tel 03-1234-5678\n","stderr":"","interrupted":false,"isImage":false}
    });
    let (code, out, _) = run("post", &input, None);
    assert_eq!(code, 0);
    let v: Value = serde_json::from_str(&out).unwrap();
    let h = &v["hookSpecificOutput"];
    assert_eq!(h["hookEventName"], "PostToolUse");
    assert_eq!(
        h["updatedToolOutput"]["stdout"],
        "contact: [REDACTED:email] tel [REDACTED:phone]\n"
    );
    assert_eq!(h["updatedToolOutput"]["interrupted"], false);
    assert!(!out.contains("taro@corp.co.jp"));
}

#[test]
fn post_is_silent_when_nothing_to_redact_or_out_of_scope() {
    let clean = json!({"tool_name":"Bash","tool_input":{"command":"psql -c 'select 1'"},
        "tool_response":{"stdout":" count\n 42\n","stderr":""}});
    assert_eq!(run("post", &clean, None).1, "");
    let other = json!({"tool_name":"Bash","tool_input":{"command":"git log"},
        "tool_response":{"stdout":"Author: a@corp.co.jp","stderr":""}});
    assert_eq!(run("post", &other, None).1, "");
}

#[test]
fn post_redacts_a_failed_call_given_as_a_string() {
    let input = json!({"tool_name":"Bash","tool_input":{"command":"psql -c 'x'"},
        "tool_response":"ERROR: Key (email)=(taro@corp.co.jp) already exists."});
    let (_, out, _) = run("post", &input, None);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        v["hookSpecificOutput"]["updatedToolOutput"],
        "ERROR: Key (email)=([REDACTED:email]) already exists."
    );
}
