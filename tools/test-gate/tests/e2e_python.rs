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
