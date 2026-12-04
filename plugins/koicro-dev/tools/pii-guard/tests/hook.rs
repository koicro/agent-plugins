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

#[test]
fn pre_allows_safe_queries_silently() {
    for cmd in [
        "psql -c 'SELECT COUNT(*) FROM users'",
        "mysql -e 'SELECT status, COUNT(*) FROM orders GROUP BY status'",
        "ls -la",
        "git status",
    ] {
        let (code, out, err) = run("pre", &pre_input(cmd), None);
        assert_eq!((code, out.as_str()), (0, ""), "{cmd} {err}");
    }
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
