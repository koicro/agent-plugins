//! 手元で使う場面。設定をリポジトリの外に置き、3 つの検査をまとめて動かす(pytest、coverage、mutmut が要る)。

mod common;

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
        assert!(stdout(&out).contains(check), "{}", stdout(&out));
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
