//! プロジェクトの設定(`test-gate.toml`)。

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// 実装のファイルの glob(プロジェクトからの相対パス)。
    pub implementation: Vec<String>,
    /// テストのファイルの glob。実装の glob に一致しても、実装とはみなさない。
    pub tests: Vec<String>,
    /// テストをすべて実行し、JUnit XML を `$TEST_GATE_JUNIT` に書き出すシェルのコマンド。
    pub test_command: String,
    /// テストを実行してカバレッジを測り、lcov を `$TEST_GATE_LCOV` に書き出すシェルのコマンド。
    pub coverage_command: String,
    pub mutants: Mutants,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mutants {
    pub tool: MutantsTool,
    /// 1 つの PR で試すミュータントの上限。
    #[serde(default = "default_max")]
    pub max: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MutantsTool {
    CargoMutants,
    Mutmut,
}

fn default_max() -> usize {
    20
}

impl Config {
    pub fn from_toml(text: &str) -> Result<Config, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }
}
