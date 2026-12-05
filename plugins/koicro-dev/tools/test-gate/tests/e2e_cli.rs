//! 手元で使う場面。設定をリポジトリの外に置き、3 つの検査をまとめて動かす(pytest、coverage、mutmut が要る)。

mod common;

use std::path::PathBuf;

use common::{Repo, assert_exit, stdout};

const CONFIG: &str = r#"implementation = ["src/**/*.py"]
tests = ["tests/**"]
test_command = "pytest -q --junitxml=\"$TEST_GATE_JUNIT\""
coverage_command = "coverage run --source=src -m pytest -q && coverage lcov -o \"$TEST_GATE_LCOV\""

[mutants]
tool = "mutmut"
"#;

const PYPROJECT: &str = "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[tool.pytest.ini_options]\npythonpath = [\"src\"]\ntestpaths = [\"tests\"]\n\n[tool.mutmut]\nsource_paths = [\"src/\"]\n";
const BASE_LIB: &str =
    "def label(n):\n    if n > 0:\n        return \"positive\"\n    return \"other\"\n";
const EXISTING_TEST: &str =
    "from demo import label\n\n\ndef test_positive():\n    assert label(1) == \"positive\"\n";
const DOUBLE: &str = "\n\ndef double(x):\n    return x * 2\n";

/// 設定もワークフローも置かず、作業の跡は手元の除外の設定(.git/info/exclude)で隠すリポジトリ。
fn repo() -> (Repo, std::path::PathBuf) {
    let repo = Repo::new(&[
        ("demo/pyproject.toml", PYPROJECT),
        ("demo/src/demo/__init__.py", BASE_LIB),
        ("demo/tests/test_label.py", EXISTING_TEST),
    ]);
    repo.write(
        ".git/info/exclude",
        "__pycache__/\n.coverage\nmutants/\n.pytest_cache/\n",
    );
    let config = repo.path().with_extension("test-gate.toml");
    std::fs::write(&config, CONFIG).unwrap();
    (repo, config)
}

fn change(repo: &Repo, test: &str) {
    repo.commit(&[
        ("demo/src/demo/__init__.py", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/test_double.py",
            &format!("from demo import double\n\n\ndef test_doubles():\n    {test}\n"),
        ),
    ]);
}

#[test]
fn all_checks_pass_with_a_config_outside_the_repository_and_leave_no_trace() {
    let (repo, config) = repo();
    change(&repo, "assert double(3) == 6");
    let out = repo.run(&[
        "all",
        "--project",
        "demo",
        "--config",
        config.to_str().unwrap(),
        "--base",
        "base",
    ]);
    assert_exit(&out, 0);
    for check in ["diff-coverage", "red-on-base", "mutants"] {
        // 途中の経過は標準エラー出力に出す。標準出力は違反(と hook の判定)だけにする
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(check),
            "{}",
            common::report(&out)
        );
    }
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    std::fs::remove_file(config).unwrap();
}

#[test]
fn all_fails_when_any_check_fails() {
    let (repo, config) = repo();
    change(&repo, "double(3)");
    let out = repo.run(&[
        "all",
        "--project",
        "demo",
        "--config",
        config.to_str().unwrap(),
        "--base",
        "base",
    ]);
    assert_exit(&out, 1);
    assert!(
        stdout(&out).contains("demo/src/demo/__init__.py:8"),
        "{}",
        stdout(&out)
    );
    std::fs::remove_file(config).unwrap();
}

#[test]
fn base_defaults_to_the_remote_default_branch() {
    let (repo, config) = repo();
    let root = repo.path().to_str().unwrap().to_string();
    repo.git(&["remote", "add", "origin", &root]);
    repo.git(&["fetch", "-q", "origin"]);
    repo.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/base",
    ]);
    change(&repo, "double(3)");
    let out = repo.run(&[
        "mutants",
        "--project",
        "demo",
        "--config",
        config.to_str().unwrap(),
    ]);
    assert_exit(&out, 1);
    assert!(
        stdout(&out).contains("demo/src/demo/__init__.py:8"),
        "{}",
        stdout(&out)
    );
    std::fs::remove_file(config).unwrap();
}

#[test]
fn missing_base_without_a_remote_default_branch_is_an_error() {
    let (repo, config) = repo();
    change(&repo, "assert double(3) == 6");
    let out = repo.run(&[
        "mutants",
        "--project",
        "demo",
        "--config",
        config.to_str().unwrap(),
    ]);
    assert_exit(&out, 2);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("--base"),
        "{}",
        common::report(&out)
    );
    std::fs::remove_file(config).unwrap();
}

#[test]
fn violations_win_over_checks_that_could_not_run() {
    let (repo, config) = repo();
    // カバレッジを取れない環境(coverage がないなど)
    std::fs::write(
        &config,
        CONFIG.replace(
            "coverage run --source=src -m pytest -q && coverage lcov -o \\\"$TEST_GATE_LCOV\\\"",
            "exit 3",
        ),
    )
    .unwrap();
    change(&repo, "double(3)");
    let out = repo.run(&[
        "all",
        "--project",
        "demo",
        "--config",
        config.to_str().unwrap(),
        "--base",
        "base",
    ]);
    assert_exit(&out, 1);
    assert!(
        stdout(&out).contains("demo/src/demo/__init__.py:8"),
        "{}",
        common::report(&out)
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("diff-coverage"),
        "{}",
        common::report(&out)
    );
    std::fs::remove_file(config).unwrap();
}

/// 利用者の設定の置き場所(`$XDG_CONFIG_HOME/test-gate/<ホスト>/<パス>.toml`)に設定を置いたリポジトリ。
fn repo_with_user_config() -> (Repo, PathBuf) {
    let (repo, config) = repo();
    std::fs::remove_file(config).unwrap();
    repo.git(&[
        "remote",
        "add",
        "origin",
        "https://example.com/acme/demo.git",
    ]);
    let home = repo.path().with_extension("config");
    let dir = home.join("test-gate/example.com/acme");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("demo.toml"),
        format!("project = \"demo\"\n{CONFIG}"),
    )
    .unwrap();
    (repo, home)
}

#[test]
fn config_and_project_are_found_from_the_remote() {
    let (repo, home) = repo_with_user_config();
    change(&repo, "double(3)");
    let out = repo.run_with_env(
        &["mutants", "--base", "base"],
        &[("XDG_CONFIG_HOME", home.to_str().unwrap())],
    );
    assert_exit(&out, 1);
    assert!(
        stdout(&out).contains("demo/src/demo/__init__.py:8"),
        "{}",
        common::report(&out)
    );
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn missing_config_without_project_is_an_error() {
    let (repo, home) = repo_with_user_config();
    std::fs::remove_dir_all(&home).unwrap();
    change(&repo, "double(3)");
    let out = repo.run_with_env(
        &["mutants", "--base", "base"],
        &[("XDG_CONFIG_HOME", home.to_str().unwrap())],
    );
    assert_exit(&out, 2);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("example.com/acme/demo.toml"),
        "{}",
        common::report(&out)
    );
}

/// Claude Code の PreToolUse の hook として、Bash のコマンド `command` を `dir` で実行する前の判定を求める。
fn hook(
    repo: &Repo,
    home: &std::path::Path,
    dir: &std::path::Path,
    command: &str,
) -> (std::process::Output, serde_json::Value) {
    use std::io::Write;
    // base は origin/HEAD(リモートの既定のブランチ)
    repo.git(&["update-ref", "refs/remotes/origin/base", "base"]);
    repo.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/base",
    ]);
    let input = serde_json::json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "tool_input": {"command": command},
        "cwd": dir,
    });
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_test-gate"))
        .arg("hook")
        .env("XDG_CONFIG_HOME", home)
        .current_dir("/")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let json = if out.stdout.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|e| panic!("{e}\n{}", common::report(&out)))
    };
    (out, json)
}

fn decision(json: &serde_json::Value) -> Option<&str> {
    json["hookSpecificOutput"]["permissionDecision"].as_str()
}

#[test]
fn hook_denies_a_push_with_violations() {
    let (repo, home) = repo_with_user_config();
    change(&repo, "double(3)");
    let (out, json) = hook(&repo, &home, repo.path(), "git push -u origin HEAD");
    assert_exit(&out, 0);
    assert_eq!(decision(&json), Some("deny"), "{}", common::report(&out));
    let reason = json["hookSpecificOutput"]["permissionDecisionReason"]
        .as_str()
        .unwrap();
    assert!(reason.contains("demo/src/demo/__init__.py:8"), "{reason}");
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn hook_lets_a_checked_push_through() {
    let (repo, home) = repo_with_user_config();
    change(&repo, "assert double(3) == 6");
    let (out, json) = hook(&repo, &home, repo.path(), "git push");
    assert_exit(&out, 0);
    assert_eq!(decision(&json), None, "{}", common::report(&out));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn hook_ignores_commands_other_than_push() {
    let (repo, home) = repo_with_user_config();
    change(&repo, "double(3)");
    let (out, json) = hook(
        &repo,
        &home,
        repo.path(),
        "git status && git commit -m 'push later'",
    );
    assert_exit(&out, 0);
    assert_eq!(json, serde_json::Value::Null, "{}", common::report(&out));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn hook_skips_repositories_without_a_config() {
    let (repo, home) = repo_with_user_config();
    std::fs::remove_dir_all(&home).unwrap();
    change(&repo, "double(3)");
    let (out, json) = hook(&repo, &home, repo.path(), "git push");
    assert_exit(&out, 0);
    assert_eq!(json, serde_json::Value::Null, "{}", common::report(&out));
}

#[test]
fn hook_warns_but_lets_the_push_through_when_checks_cannot_run() {
    let (repo, home) = repo_with_user_config();
    // pytest も coverage もない環境
    let config = home.join("test-gate/example.com/acme/demo.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    let broken: String = text
        .lines()
        .map(|l| {
            if l.starts_with("test_command") || l.starts_with("coverage_command") {
                format!("{} = \"exit 127\"", l.split(' ').next().unwrap())
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&config, broken).unwrap();
    change(&repo, "assert double(3) == 6");
    let (out, json) = hook(&repo, &home, repo.path(), "git push");
    assert_exit(&out, 0);
    assert_eq!(decision(&json), None, "{}", common::report(&out));
    let context = json["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or_default();
    assert!(
        context.contains("diff-coverage"),
        "{}",
        common::report(&out)
    );
    assert!(
        json["systemMessage"].as_str().is_some(),
        "{}",
        common::report(&out)
    );
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn hook_follows_git_dash_c() {
    let (repo, home) = repo_with_user_config();
    change(&repo, "double(3)");
    let parent = repo.path().parent().unwrap().to_path_buf();
    let name = repo
        .path()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let (out, json) = hook(&repo, &home, &parent, &format!("git -C {name} push"));
    assert_eq!(decision(&json), Some("deny"), "{}", common::report(&out));
    std::fs::remove_dir_all(home).unwrap();
}
