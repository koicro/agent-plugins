use test_gate::config::{Config, MutantsTool};

#[test]
fn reads_a_full_config() {
    let c = Config::from_toml(
        r#"
implementation = ["src/**"]
tests = ["tests/**"]
test_command = "pytest --junitxml=$TEST_GATE_JUNIT"
coverage_command = "coverage lcov -o $TEST_GATE_LCOV"

[mutants]
tool = "mutmut"
max = 5
"#,
    )
    .unwrap();
    assert_eq!(c.implementation, ["src/**"]);
    assert_eq!(c.tests, ["tests/**"]);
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
}

#[test]
fn unknown_keys_and_tools_are_errors() {
    assert!(Config::from_toml("implementation = []\ntests = []\ntest_command = \"t\"\ncoverage_command = \"c\"\ntypo = 1\n[mutants]\ntool = \"mutmut\"\n").is_err());
    assert!(Config::from_toml("implementation = []\ntests = []\ntest_command = \"t\"\ncoverage_command = \"c\"\n[mutants]\ntool = \"pit\"\n").is_err());
}
