//! プロジェクトの設定(`test-gate.toml`)。

use std::path::PathBuf;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// プロジェクトのディレクトリ(リポジトリのルートからの相対パス)。`--project` を省いたときに使う。
    #[serde(default)]
    pub project: Option<String>,
    /// 実装のファイルの glob(プロジェクトからの相対パス)。
    pub implementation: Vec<String>,
    /// テストのファイルの glob。実装の glob に一致しても、実装とはみなさない。
    pub tests: Vec<String>,
    /// テストをすべて実行し、JUnit XML を `$TEST_GATE_JUNIT` に書き出すシェルのコマンド。
    pub test_command: String,
    /// テストのうち、`$TEST_GATE_TEST_FILES`(改行で区切ったファイルのパス)のファイルにあるものだけを実行し、
    /// JUnit XML を `$TEST_GATE_JUNIT` に書き出すシェルのコマンド。red-on-base が使う。省くと、常にすべて実行する。
    #[serde(default)]
    pub test_files_command: Option<String>,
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

/// 利用者の設定の、置き場所(`test-gate/`)からの名前。リモートの URL の、ホストとパスから決める。
/// `https://github.com/acme/demo.git`、`git@github.com:acme/demo.git` は、どちらも `github.com/acme/demo.toml`。
/// ローカルのパスや、名前に使えない部分を含む URL では `None`。
pub fn user_config_name(remote: &str) -> Option<PathBuf> {
    let (authority, path) = if let Some((scheme, rest)) = remote.split_once("://") {
        if scheme == "file" {
            return None;
        }
        rest.split_once('/')?
    } else {
        // scp の形(user@host:path)。: より前に / があればローカルのパス
        let (host, path) = remote.split_once(':')?;
        if host.contains('/') {
            return None;
        }
        (host, path)
    };
    // 認証の情報(user:token@)とポートは除く
    let host = authority.rsplit('@').next()?;
    let host = host.split(':').next()?;
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let safe = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.~".contains(c))
    };
    let segments: Vec<&str> = path.split('/').collect();
    if !safe(host) || !segments.iter().all(|s| safe(s)) {
        return None;
    }
    let (last, dirs) = segments.split_last()?;
    let mut name = PathBuf::from(host);
    for s in dirs {
        name.push(s);
    }
    name.push(format!("{last}.toml"));
    Some(name)
}

/// 利用者の設定の置き場所。`$XDG_CONFIG_HOME/test-gate`、なければ `~/.config/test-gate`。
pub fn user_config_dir() -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_CONFIG_HOME") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => PathBuf::from(std::env::var_os("HOME")?).join(".config"),
    };
    Some(base.join("test-gate"))
}
