//! Python のプロジェクト(pytest、coverage、mutmut が要る)で 3 つの検査を動かす。

mod common;

use common::{Repo, assert_exit, stdout};

const CONFIG: &str = r#"implementation = ["src/**/*.py"]
tests = ["tests/**"]
test_command = "pytest -q --junitxml=\"$TEST_GATE_JUNIT\""
coverage_command = "coverage run --source=src -m pytest -q && coverage lcov -o \"$TEST_GATE_LCOV\""

[mutants]
tool = "mutmut"
"#;

const PYPROJECT: &str = r#"[project]
name = "demo"
version = "0.1.0"

[tool.pytest.ini_options]
pythonpath = ["src"]
testpaths = ["tests"]

[tool.mutmut]
source_paths = ["src/"]
"#;

const BASE_LIB: &str =
    "def label(n):\n    if n > 0:\n        return \"positive\"\n    return \"other\"\n";
const EXISTING_TEST: &str =
    "from demo import label\n\n\ndef test_positive():\n    assert label(1) == \"positive\"\n";
const DOUBLE: &str = "\n\ndef double(x):\n    return x * 2\n";

fn repo() -> Repo {
    Repo::new(&[
        (
            ".gitignore",
            "__pycache__/\n.coverage\nmutants/\n.pytest_cache/\n",
        ),
        ("demo/pyproject.toml", PYPROJECT),
        ("demo/test-gate.toml", CONFIG),
        ("demo/src/demo/__init__.py", BASE_LIB),
        ("demo/tests/test_label.py", EXISTING_TEST),
    ])
}

#[test]
fn new_function_with_a_test_that_checks_it_passes_every_check() {
    let repo = repo();
    repo.commit(&[
        ("demo/src/demo/__init__.py", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/test_double.py",
            "from demo import double\n\n\ndef test_doubles():\n    assert double(3) == 6\n",
        ),
    ]);
    for check in ["diff-coverage", "red-on-base", "mutants"] {
        assert_exit(&repo.check(check, "demo"), 0);
    }
}

#[test]
fn test_that_checks_nothing_fails_only_mutants() {
    let repo = repo();
    repo.commit(&[
        ("demo/src/demo/__init__.py", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/test_double.py",
            "from demo import double\n\n\ndef test_doubles():\n    double(3)\n",
        ),
    ]);
    assert_exit(&repo.check("diff-coverage", "demo"), 0);
    assert_exit(&repo.check("red-on-base", "demo"), 0);
    let out = repo.check("mutants", "demo");
    assert_exit(&out, 1);
    assert!(
        stdout(&out).contains("demo/src/demo/__init__.py:8"),
        "{}",
        stdout(&out)
    );
}

#[test]
fn new_test_passing_on_base_fails_red_on_base() {
    let repo = repo();
    repo.commit(&[
        ("demo/src/demo/__init__.py", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/test_label.py",
            &format!("{EXISTING_TEST}\n\ndef test_other():\n    assert label(0) == \"other\"\n"),
        ),
    ]);
    let out = repo.check("red-on-base", "demo");
    assert_exit(&out, 1);
    assert!(
        stdout(&out).contains("test_other が base の実装でも成功した"),
        "{}",
        stdout(&out)
    );
}

#[test]
fn changed_line_not_run_by_tests_fails_diff_coverage() {
    let repo = repo();
    repo.commit(&[("demo/src/demo/__init__.py", &format!("{BASE_LIB}{DOUBLE}"))]);
    let out = repo.check("diff-coverage", "demo");
    assert_exit(&out, 1);
    assert!(
        stdout(&out).contains("demo/src/demo/__init__.py:8"),
        "{}",
        stdout(&out)
    );
}

#[test]
fn mutmut_failure_shows_why() {
    let repo = repo();
    repo.commit(&[
        ("demo/src/demo/__init__.py", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/test_double.py",
            "from demo import double\n\n\ndef test_doubles():\n    assert double(3) == 7\n",
        ),
    ]);
    let out = repo.check("mutants", "demo");
    assert_exit(&out, 2);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("test_doubles"), "{}", common::report(&out));
}

/// 変更していない関数のミュータントについては、位置を調べるために mutmut を呼ばない。
#[test]
fn mutants_of_unchanged_functions_are_not_shown() {
    let repo = repo();
    let many: String = (0..10)
        .map(|i| format!("\n\ndef f{i}(x):\n    return x + {i} * 2 - 1\n"))
        .collect();
    repo.commit(&[("demo/src/demo/__init__.py", &format!("{BASE_LIB}{many}"))]);
    repo.git(&["branch", "-f", "base"]);
    repo.commit(&[
        (
            "demo/src/demo/__init__.py",
            &format!("{BASE_LIB}{many}{DOUBLE}"),
        ),
        (
            "demo/tests/test_double.py",
            "from demo import double\n\n\ndef test_doubles():\n    assert double(3) == 6\n",
        ),
    ]);
    // mutmut の呼び出しを記録してから本物に渡す
    let real = String::from_utf8(
        std::process::Command::new("sh")
            .args(["-c", "command -v mutmut"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let bin = repo.path().join(".shim");
    std::fs::create_dir_all(&bin).unwrap();
    let log = repo.path().join(".shim.log");
    let shim = bin.join("mutmut");
    std::fs::write(
        &shim,
        format!(
            "#!/bin/sh\necho \"$1\" >> '{}'\nexec '{}' \"$@\"\n",
            log.display(),
            real.trim()
        ),
    )
    .unwrap();
    std::process::Command::new("chmod")
        .args(["+x", shim.to_str().unwrap()])
        .status()
        .unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let out = repo.run_with_env(
        &["mutants", "--project", "demo", "--base", "base"],
        &[("PATH", &path)],
    );
    assert_exit(&out, 0);
    let shows = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .filter(|l| *l == "show")
        .count();
    // double のミュータントは数件。f0 から f9 のミュータント(数十件)は調べない
    assert!(
        shows <= 3,
        "show を {shows} 回呼んだ\n{}",
        common::report(&out)
    );
}

/// mutmut は .git の中の作業ツリーで動かし、変更したファイルだけを変異させる。利用者の作業ツリーには何も残さない。
#[test]
fn mutmut_runs_outside_the_working_tree_on_changed_files_only() {
    let repo = repo();
    repo.commit(&[(
        "demo/src/demo/other.py",
        "def triple(x):\n    return x * 3\n",
    )]);
    repo.git(&["branch", "-f", "base"]);
    repo.commit(&[
        ("demo/src/demo/__init__.py", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/test_double.py",
            "from demo import double\n\n\ndef test_doubles():\n    assert double(3) == 6\n",
        ),
    ]);
    let out = repo.check("mutants", "demo");
    assert_exit(&out, 0);
    assert_eq!(
        repo.git(&["status", "--porcelain", "--ignored"]),
        "",
        "{}",
        common::report(&out)
    );
    let work = repo
        .path()
        .join(".git/test-gate/mutmut/demo/mutants/src/demo");
    assert!(
        work.join("__init__.py.spans").exists(),
        "{}",
        common::report(&out)
    );
    // mutmut はすべてのファイルを複製し、変異させたファイルにだけ .spans を書く
    assert!(!work.join("other.py.spans").exists());
}

/// red-on-base で、変更したテストのファイルだけを実行する設定。テストのコマンドを `test_command`、
/// ファイルを指定するコマンドを `test_files_command` に置き、後者はツリーの名前と渡されたファイルを
/// `$FILES_LOG` に記録する。
fn narrowed_config(test_command: &str, test_files_command: &str) -> String {
    CONFIG.replace(
        "test_command = \"pytest -q --junitxml=\\\"$TEST_GATE_JUNIT\\\"\"\n",
        &format!(
            "test_command = \"{test_command}\"\ntest_files_command = \"echo $(basename \\\"$(dirname \\\"$PWD\\\")\\\") $TEST_GATE_TEST_FILES >> \\\"$FILES_LOG\\\"; {test_files_command}\"\n"
        ),
    )
}

const PYTEST: &str = "pytest -q --junitxml=\\\"$TEST_GATE_JUNIT\\\"";

fn narrowed_repo(test_command: &str, test_files_command: &str) -> Repo {
    let repo = repo();
    repo.commit(&[(
        "demo/test-gate.toml",
        &narrowed_config(test_command, test_files_command),
    )]);
    repo.git(&["branch", "-f", "base"]);
    repo
}

/// red-on-base を実行し、`test_files_command` が記録した行(ツリーの名前とファイル)を返す。
fn red_on_base_logged(repo: &Repo) -> (std::process::Output, Vec<String>) {
    let log = repo.path().join(".files.log");
    let out = repo.run_with_env(
        &["red-on-base", "--project", "demo", "--base", "base"],
        &[("FILES_LOG", log.to_str().unwrap())],
    );
    let lines = std::fs::read_to_string(&log)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect();
    (out, lines)
}

/// 変更したテストのファイルだけを実行する。base にないファイルは、base では実行しない。
#[test]
fn red_on_base_runs_only_changed_test_files() {
    // テストをすべて実行するコマンドは結果を出さないので、使えば検査を実行できない
    let repo = narrowed_repo("exit 0", &format!("{PYTEST} $TEST_GATE_TEST_FILES"));
    repo.commit(&[
        ("demo/src/demo/__init__.py", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/test_double.py",
            "from demo import double\n\n\ndef test_doubles():\n    assert double(3) == 6\n",
        ),
    ]);
    let (out, lines) = red_on_base_logged(&repo);
    assert_exit(&out, 0);
    assert_eq!(lines.len(), 2, "{lines:?}\n{}", common::report(&out));
    assert!(
        lines.iter().all(|l| l.ends_with(" tests/test_double.py")),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"mixed tests/test_double.py".to_string()),
        "{lines:?}"
    );
    assert!(!lines.iter().any(|l| l.starts_with("base ")), "{lines:?}");
}

#[test]
fn red_on_base_with_changed_test_files_finds_new_tests_passing_on_base() {
    let repo = narrowed_repo("exit 0", &format!("{PYTEST} $TEST_GATE_TEST_FILES"));
    repo.commit(&[
        ("demo/src/demo/__init__.py", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/test_label.py",
            &format!("{EXISTING_TEST}\n\ndef test_other():\n    assert label(0) == \"other\"\n"),
        ),
    ]);
    let (out, lines) = red_on_base_logged(&repo);
    assert_exit(&out, 1);
    assert!(
        stdout(&out).contains("test_other が base の実装でも成功した"),
        "{}",
        stdout(&out)
    );
    assert!(
        lines.contains(&"base tests/test_label.py".to_string()),
        "{lines:?}"
    );
}

/// 変更したテストのファイルに新しいテストがなくても、ほかのファイルのテストが変更で新しくなることがある
/// (共有の fixture を変えた場合など)。そのときは、テストをすべて実行して判定する。
#[test]
fn red_on_base_runs_all_tests_when_changed_test_files_have_no_new_tests() {
    let repo = narrowed_repo(PYTEST, &format!("{PYTEST} $TEST_GATE_TEST_FILES"));
    let fixture = |params: &str| {
        format!(
            "import pytest\n\n\n@pytest.fixture(params=[{params}])\ndef n(request):\n    return request.param\n"
        )
    };
    let test = format!(
        "{EXISTING_TEST}\n\ndef test_positive_n(n):\n    assert label(n) == \"positive\"\n"
    );
    repo.commit(&[
        ("demo/tests/conftest.py", &fixture("1")),
        ("demo/tests/test_label.py", &test),
    ]);
    repo.git(&["branch", "-f", "base"]);
    // 負の数も positive にし、fixture に -1 を足す。新しいテスト test_positive_n[-1] は test_label.py にある
    repo.commit(&[
        (
            "demo/src/demo/__init__.py",
            &BASE_LIB.replace("n > 0", "n != 0"),
        ),
        ("demo/tests/conftest.py", &fixture("1, -1")),
    ]);
    let (out, lines) = red_on_base_logged(&repo);
    assert_exit(&out, 0);
    assert!(!lines.is_empty(), "{}", common::report(&out));
}

#[test]
fn red_on_base_runs_all_tests_when_changed_test_files_give_no_results() {
    let repo = narrowed_repo(PYTEST, "exit 0");
    repo.commit(&[
        ("demo/src/demo/__init__.py", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/test_double.py",
            "from demo import double\n\n\ndef test_doubles():\n    assert double(3) == 6\n",
        ),
    ]);
    let (out, lines) = red_on_base_logged(&repo);
    assert_exit(&out, 0);
    assert!(!lines.is_empty(), "{}", common::report(&out));
}
