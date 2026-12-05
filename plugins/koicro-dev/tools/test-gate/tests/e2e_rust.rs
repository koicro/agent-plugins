//! Rust のプロジェクト(cargo-nextest、cargo-llvm-cov、cargo-mutants が要る)で 3 つの検査を動かす。

mod common;

use common::{Repo, assert_exit, stdout};

const CONFIG: &str = r#"implementation = ["src/**"]
tests = ["tests/**"]
test_command = "rm -f target/nextest/ci/junit.xml; cargo nextest run --profile ci --no-fail-fast; cp target/nextest/ci/junit.xml \"$TEST_GATE_JUNIT\""
coverage_command = "cargo llvm-cov --lcov --output-path \"$TEST_GATE_LCOV\""

[mutants]
tool = "cargo-mutants"
"#;

const BASE_LIB: &str =
    "pub fn label(n: i32) -> &'static str {\n    if n > 0 { \"positive\" } else { \"other\" }\n}\n";
const EXISTING_TEST: &str =
    "#[test]\nfn positive() {\n    assert_eq!(demo::label(1), \"positive\");\n}\n";
const DOUBLE: &str = "\npub fn double(x: i32) -> i32 {\n    x * 2\n}\n";

fn repo() -> Repo {
    let repo = Repo::new(&[
        (".gitignore", "target/\nmutants.out*/\n"),
        (
            "demo/Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        (
            "demo/.config/nextest.toml",
            "[profile.ci.junit]\npath = \"junit.xml\"\n",
        ),
        ("demo/test-gate.toml", CONFIG),
        ("demo/src/lib.rs", BASE_LIB),
        ("demo/tests/label.rs", EXISTING_TEST),
    ]);
    let out = std::process::Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(repo.path().join("demo"))
        .output()
        .unwrap();
    assert!(out.status.success());
    repo.commit(&[]);
    repo.git(&["branch", "-f", "base"]);
    repo
}

#[test]
fn new_function_with_a_test_that_checks_it_passes_every_check() {
    let repo = repo();
    repo.commit(&[
        ("demo/src/lib.rs", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/double.rs",
            "#[test]\nfn doubles() {\n    assert_eq!(demo::double(3), 6);\n}\n",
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
        ("demo/src/lib.rs", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/double.rs",
            "#[test]\nfn doubles() {\n    let _ = demo::double(3);\n}\n",
        ),
    ]);
    assert_exit(&repo.check("diff-coverage", "demo"), 0);
    assert_exit(&repo.check("red-on-base", "demo"), 0);
    let out = repo.check("mutants", "demo");
    assert_exit(&out, 1);
    assert!(
        stdout(&out).contains("demo/src/lib.rs:6"),
        "{}",
        stdout(&out)
    );
}

#[test]
fn new_test_passing_on_base_fails_red_on_base() {
    let repo = repo();
    repo.commit(&[
        ("demo/src/lib.rs", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/label.rs",
            &format!("{EXISTING_TEST}\n#[test]\nfn other() {{\n    assert_eq!(demo::label(0), \"other\");\n}}\n"),
        ),
    ]);
    let out = repo.check("red-on-base", "demo");
    assert_exit(&out, 1);
    assert!(
        stdout(&out).contains("label::other が base の実装でも成功した"),
        "{}",
        stdout(&out)
    );
}

#[test]
fn changed_line_not_run_by_tests_fails_diff_coverage() {
    let repo = repo();
    repo.commit(&[("demo/src/lib.rs", &format!("{BASE_LIB}{DOUBLE}"))]);
    let out = repo.check("diff-coverage", "demo");
    assert_exit(&out, 1);
    assert!(
        stdout(&out).contains("demo/src/lib.rs:6"),
        "{}",
        stdout(&out)
    );
}

#[test]
fn source_tree_is_left_clean() {
    let repo = repo();
    repo.commit(&[
        ("demo/src/lib.rs", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/double.rs",
            "#[test]\nfn doubles() {\n    let _ = demo::double(3);\n}\n",
        ),
    ]);
    repo.check("red-on-base", "demo");
    repo.check("mutants", "demo");
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    assert_eq!(repo.git(&["worktree", "list"]).lines().count(), 1);
}

#[test]
fn test_configuration_added_with_the_change_is_used_on_base() {
    let repo = repo();
    repo.git(&["rm", "-q", "demo/.config/nextest.toml"]);
    repo.commit(&[]);
    repo.git(&["branch", "-f", "base"]);
    repo.commit(&[
        (
            "demo/.config/nextest.toml",
            "[profile.ci.junit]\npath = \"junit.xml\"\n",
        ),
        ("demo/src/lib.rs", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/double.rs",
            "#[test]\nfn doubles() {\n    assert_eq!(demo::double(3), 6);\n}\n",
        ),
    ]);
    assert_exit(&repo.check("red-on-base", "demo"), 0);
}

/// README の例の `test_files_command` で、変更した統合テストだけを実行する。
#[test]
fn red_on_base_runs_only_changed_integration_tests() {
    let repo = repo();
    // テストをすべて実行するコマンドは結果を出さないので、使えば検査を実行できない
    let config = CONFIG.replace(
        "test_command = \"rm -f target/nextest/ci/junit.xml; cargo nextest run --profile ci --no-fail-fast; cp target/nextest/ci/junit.xml \\\"$TEST_GATE_JUNIT\\\"\"\n",
        "test_command = \"exit 0\"\ntest_files_command = \"rm -f target/nextest/ci/junit.xml; set --; for f in $TEST_GATE_TEST_FILES; do case $f in tests/*/*) ;; tests/*.rs) f=${f#tests/}; set -- \\\"$@\\\" --test \\\"${f%.rs}\\\" ;; esac; done; [ $# -gt 0 ] && cargo nextest run --profile ci --no-fail-fast \\\"$@\\\"; cp target/nextest/ci/junit.xml \\\"$TEST_GATE_JUNIT\\\"\"\n",
    );
    assert_ne!(config, CONFIG);
    repo.commit(&[("demo/test-gate.toml", &config)]);
    repo.git(&["branch", "-f", "base"]);
    repo.commit(&[
        ("demo/src/lib.rs", &format!("{BASE_LIB}{DOUBLE}")),
        (
            "demo/tests/double.rs",
            "#[test]\nfn doubles() {\n    assert_eq!(demo::double(3), 6);\n}\n",
        ),
    ]);
    let out = repo.check("red-on-base", "demo");
    assert_exit(&out, 0);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("新しいテスト demo::double::doubles"),
        "{}",
        common::report(&out)
    );
}
