//! Python の mutmut(3.x)。
//!
//! mutmut には、実行せずに一覧を出すコマンドがない。どのミュータントにも一致しない名前を指定して
//! `mutmut run` すると、ミュータントを作った後で「一致するものがない」というエラーで終わり、
//! どれも試さない。その後の `mutmut results --all true` を一覧として使う。各ミュータントの行は `mutmut show` の差分から求める。差分の行番号は関数の
//! 先頭からの番号なので、差分の元の行の並びをファイルの中で探して、ファイルの行番号に直す。

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::git::{output, run};
use crate::mutants::{Adapter, Mutant};

/// `mutmut results` の出力を、名前と状態の組にする。
pub fn parse_results(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| l.trim().split_once(": "))
        .map(|(name, status)| (name.to_string(), status.to_string()))
        .collect()
}

/// テストが失敗しなかったミュータント。どのテストも実行しない関数のミュータント(no tests)を含む。
pub fn survived(status: &str) -> bool {
    matches!(status, "survived" | "no tests")
}

/// ミュータントの名前のモジュールの部分(`pkg.mod`)が、ファイル(`src/pkg/mod.py`、
/// `src/pkg/mod/__init__.py`)と一致しうるか。
pub fn might_be_in(name: &str, file: &str) -> bool {
    let Some((module, _)) = name.rsplit_once('.') else {
        return false;
    };
    let Some(stem) = file.strip_suffix(".py") else {
        return false;
    };
    let stem = stem.strip_suffix("/__init__").unwrap_or(stem);
    let module = module.replace('.', "/");
    stem == module || stem.ends_with(&format!("/{module}"))
}

/// `mutmut show` の差分から、ファイルと、変異した行の範囲(ファイルの行番号)を求める。
/// `read` はプロジェクトからの相対パスのファイルの中身を返す。
pub fn locate(show: &str, read: impl Fn(&str) -> Option<String>) -> Option<(String, u32, u32)> {
    let file = show
        .lines()
        .find_map(|l| l.strip_prefix("--- "))?
        .trim()
        .trim_start_matches("./")
        .to_string();
    let body = show.lines().skip_while(|l| !l.starts_with("@@")).skip(1);
    let mut old: Vec<(&str, bool)> = Vec::new();
    for l in body {
        if let Some(rest) = l.strip_prefix(' ') {
            old.push((rest, false));
        } else if let Some(rest) = l.strip_prefix('-') {
            old.push((rest, true));
        }
    }
    let first = old.iter().position(|(_, removed)| *removed)?;
    let last = old.iter().rposition(|(_, removed)| *removed)?;
    let content = read(&file)?;
    let lines: Vec<&str> = content.lines().collect();
    let found = |eq: &dyn Fn(&str, &str) -> bool| {
        (0..lines.len().saturating_sub(old.len() - 1)).find(|&i| {
            old.iter()
                .enumerate()
                .all(|(k, (l, _))| eq(lines[i + k], l))
        })
    };
    // メソッドは字下げを除いて表示されるため、完全に一致しなければ行頭の空白を除いて比べる
    let start =
        found(&|a, b| a == b).or_else(|| found(&|a, b| a.trim_start() == b.trim_start()))?;
    Some((file, (start + first + 1) as u32, (start + last + 1) as u32))
}

fn describe(show: &str) -> String {
    let removed = show
        .lines()
        .find(|l| l.starts_with('-') && !l.starts_with("---"));
    let added = show
        .lines()
        .find(|l| l.starts_with('+') && !l.starts_with("+++"));
    match (removed, added) {
        (Some(r), Some(a)) => format!("`{}` を `{}` に変える", r[1..].trim(), a[1..].trim()),
        (Some(r), None) => format!("`{}` を消す", r[1..].trim()),
        _ => "変異".to_string(),
    }
}

/// どのミュータントにも一致しない名前。
const LIST_ONLY: &str = "test-gate-list-only-matches-nothing";

pub struct Mutmut {
    project: PathBuf,
}

impl Mutmut {
    pub fn new(project: &Path) -> Mutmut {
        Mutmut {
            project: project.to_path_buf(),
        }
    }

    fn mutmut(&self, args: &[&str]) -> Result<String, String> {
        run(Command::new("mutmut").args(args).current_dir(&self.project))
    }

    fn results(&self) -> Result<Vec<(String, String)>, String> {
        Ok(parse_results(&self.mutmut(&["results", "--all", "true"])?))
    }
}

impl Adapter for Mutmut {
    fn list(&self, files: &[String]) -> Result<Vec<Mutant>, String> {
        let out = output(
            Command::new("mutmut")
                .args(["run", LIST_ONLY])
                .current_dir(&self.project),
        )?;
        let stderr = String::from_utf8_lossy(&out.stderr);
        if !out.status.success() && !stderr.contains("nothing matches") {
            // mutmut は失敗の原因(テストの失敗など)を標準出力に書く。長いので末尾だけを示す
            let stdout = String::from_utf8_lossy(&out.stdout);
            let lines: Vec<&str> = stdout.lines().collect();
            let tail = lines[lines.len().saturating_sub(30)..].join("\n");
            return Err(format!(
                "mutmut でミュータントを作れない ({})\n{tail}\n{stderr}",
                out.status
            ));
        }
        let mut mutants = Vec::new();
        for (name, _) in self.results()? {
            if !files.iter().any(|f| might_be_in(&name, f)) {
                continue;
            }
            let show = self.mutmut(&["show", &name])?;
            let located = locate(&show, |f| {
                std::fs::read_to_string(self.project.join(f)).ok()
            });
            let Some((file, start_line, end_line)) = located else {
                return Err(format!(
                    "mutmut のミュータント {name} の位置をファイルの中で見つけられない\n{show}"
                ));
            };
            mutants.push(Mutant {
                description: describe(&show),
                id: name,
                file,
                start_line,
                end_line,
            });
        }
        Ok(mutants)
    }

    fn survivors(&self, ids: &[String]) -> Result<Vec<String>, String> {
        let mut args = vec!["run"];
        args.extend(ids.iter().map(String::as_str));
        self.mutmut(&args)?;
        Ok(self
            .results()?
            .into_iter()
            .filter(|(name, status)| ids.contains(name) && survived(status))
            .map(|(name, _)| name)
            .collect())
    }
}
