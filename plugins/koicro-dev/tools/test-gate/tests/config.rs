use std::path::PathBuf;

use test_gate::config::{Config, MutantsTool, user_config_name};

#[test]
fn reads_a_full_config() {
    let c = Config::from_toml(
        r#"
implementation = ["src/**"]
tests = ["tests/**"]
test_command = "pytest --junitxml=$TEST_GATE_JUNIT"
test_files_command = "pytest --junitxml=$TEST_GATE_JUNIT $TEST_GATE_TEST_FILES"
coverage_command = "coverage lcov -o $TEST_GATE_LCOV"

[mutants]
tool = "mutmut"
max = 5
"#,
    )
    .unwrap();
    assert_eq!(c.implementation, ["src/**"]);
    assert_eq!(c.tests, ["tests/**"]);
    assert_eq!(
        c.test_files_command.as_deref(),
        Some("pytest --junitxml=$TEST_GATE_JUNIT $TEST_GATE_TEST_FILES")
    );
    assert_eq!(c.mutants.tool, MutantsTool::Mutmut);
    assert_eq!(c.mutants.max, 5);
}

#[test]
fn max_mutants_defaults_to_twenty() {
    let c = Config::from_toml(
        "implementation = [\"src/**\"]\ntests = []\ntest_command = \"t\"\ncoverage_command = \"c\"\n[mutants]\ntool = \"cargo-mutants\"\n",
    )
    .unwrap();
    assert_eq!(c.mutants.tool, MutantsTool::CargoMutants);
    assert_eq!(c.mutants.max, 20);
    assert_eq!(c.test_files_command, None);
}

#[test]
fn unknown_keys_and_tools_are_errors() {
    assert!(Config::from_toml("implementation = []\ntests = []\ntest_command = \"t\"\ncoverage_command = \"c\"\ntypo = 1\n[mutants]\ntool = \"mutmut\"\n").is_err());
    assert!(Config::from_toml("implementation = []\ntests = []\ntest_command = \"t\"\ncoverage_command = \"c\"\n[mutants]\ntool = \"pit\"\n").is_err());
}

#[test]
fn project_is_optional() {
    let base = "implementation = []\ntests = []\ntest_command = \"t\"\ncoverage_command = \"c\"\n[mutants]\ntool = \"mutmut\"\n";
    assert_eq!(Config::from_toml(base).unwrap().project, None);
    let c = Config::from_toml(&format!("project = \"services/api\"\n{base}")).unwrap();
    assert_eq!(c.project.as_deref(), Some("services/api"));
}

#[test]
fn user_config_is_named_after_the_remote() {
    let expected = Some(PathBuf::from("github.com/acme/demo.toml"));
    assert_eq!(
        user_config_name("https://github.com/acme/demo.git"),
        expected
    );
    assert_eq!(user_config_name("https://github.com/acme/demo"), expected);
    assert_eq!(user_config_name("git@github.com:acme/demo.git"), expected);
    assert_eq!(
        user_config_name("ssh://git@github.com:22/acme/demo.git"),
        expected
    );
    // 認証の情報は名前に含めない
    assert_eq!(
        user_config_name("https://user:token@github.com/acme/demo.git"),
        expected
    );
    assert_eq!(
        user_config_name("https://github.com/acme/my.repo.git"),
        Some(PathBuf::from("github.com/acme/my.repo.toml"))
    );
    assert_eq!(
        user_config_name("https://gitlab.example.com/group/sub/demo.git"),
        Some(PathBuf::from("gitlab.example.com/group/sub/demo.toml"))
    );
}

#[test]
fn local_or_unsafe_remotes_have_no_user_config() {
    assert_eq!(user_config_name("/srv/git/demo.git"), None);
    assert_eq!(user_config_name("file:///srv/git/demo.git"), None);
    assert_eq!(user_config_name("../demo"), None);
    assert_eq!(
        user_config_name("https://github.com/acme/../../etc/passwd"),
        None
    );
    assert_eq!(user_config_name("https://github.com"), None);
}
