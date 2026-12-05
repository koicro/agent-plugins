//! test-gate <diff-coverage|red-on-base|mutants|all> --project <ディレクトリ> [--base <base のコミット>] [--config <設定のファイル>]
//!
//! `--base` を省くと origin/HEAD(リモートの既定のブランチ)、`--config` を省くとプロジェクトの test-gate.toml を使う。
//! 終了コードは、0 が違反なし、1 が違反あり、2 が検査を実行できなかったこと。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use test_gate::config::Config;
use test_gate::diff::{ChangedLines, changed_files, changed_lines};
use test_gate::git::{TempDir, Worktree, git, shell};
use test_gate::lcov::Lcov;
use test_gate::scope::Scope;
use test_gate::{adapters, coverage, junit, lcov, mutants, red};

const USAGE: &str = "使い方 test-gate <diff-coverage|red-on-base|mutants|all> --project <ディレクトリ> [--base <base のコミット>] [--config <設定のファイル>]";
const CHECKS: [&str; 3] = ["diff-coverage", "red-on-base", "mutants"];

fn main() -> ExitCode {
    match run() {
        Ok(violations) if violations.is_empty() => ExitCode::SUCCESS,
        Ok(violations) => {
            for v in violations {
                println!("::error::{v}");
            }
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("test-gate: {e}");
            ExitCode::from(2)
        }
    }
}

/// 検査の対象のプロジェクト。
struct Project {
    /// プロジェクトのディレクトリ(絶対パス)
    dir: PathBuf,
    /// リポジトリのルートからプロジェクトまでのパス(末尾は `/`、ルートなら空)
    prefix: String,
    merge_base: String,
    /// プロジェクトからの相対パスでの差分
    diff: String,
    config: Config,
    scope: Scope,
}

impl Project {
    fn open(dir: &str, base: Option<&str>, config: Option<&str>) -> Result<Project, String> {
        let dir = std::fs::canonicalize(dir).map_err(|e| format!("{dir} を開けない ({e})"))?;
        let base = match base {
            Some(b) => b.to_string(),
            None => git(&dir, &["rev-parse", "--verify", "-q", "origin/HEAD"])
                .map(|s| s.trim().to_string())
                .map_err(|_| {
                    "origin/HEAD がないため base を決められない。--base で指定する".to_string()
                })?,
        };
        let base = base.as_str();
        let prefix = git(&dir, &["rev-parse", "--show-prefix"])?
            .trim()
            .to_string();
        let merge_base = git(&dir, &["merge-base", base, "HEAD"])?.trim().to_string();
        let diff = git(
            &dir,
            &[
                "diff",
                "-U0",
                "--no-color",
                "--relative",
                &merge_base,
                "HEAD",
            ],
        )?;
        let path = match config {
            Some(c) => PathBuf::from(c),
            None => dir.join("test-gate.toml"),
        };
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("{} を読めない ({e})", path.display()))?;
        let config = Config::from_toml(&text)
            .map_err(|e| format!("{} が正しくない ({e})", path.display()))?;
        let scope = Scope::new(&config.implementation, &config.tests)?;
        Ok(Project {
            dir,
            prefix,
            merge_base,
            diff,
            config,
            scope,
        })
    }

    /// 変更した実装の行。
    fn changed_implementation(&self) -> ChangedLines {
        changed_lines(&self.diff)
            .into_iter()
            .filter(|(f, _)| self.scope.is_implementation(f))
            .collect()
    }

    /// リポジトリのルートからのパス。メッセージに使う。
    fn shown(&self, file: &str) -> String {
        format!("{}{file}", self.prefix)
    }
}

fn run() -> Result<Vec<String>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (check, rest) = args.split_first().ok_or(USAGE)?;
    let flag = |name: &str| {
        rest.iter()
            .position(|a| a == name)
            .and_then(|i| rest.get(i + 1))
            .map(String::as_str)
    };
    if check != "all" && !CHECKS.contains(&check.as_str()) {
        return Err(USAGE.to_string());
    }
    let project = Project::open(
        flag("--project").ok_or(USAGE)?,
        flag("--base"),
        flag("--config"),
    )?;
    if check != "all" {
        return run_check(&project, check);
    }
    // すべての検査を最後まで実行し、違反をまとめる。実行できなかった検査があれば、それを失敗として返す
    let mut violations = Vec::new();
    let mut errors = Vec::new();
    for check in CHECKS {
        println!("== {check}");
        match run_check(&project, check) {
            Ok(v) => violations.extend(v.into_iter().map(|v| format!("{check} {v}"))),
            Err(e) => errors.push(format!("{check} {e}")),
        }
    }
    if errors.is_empty() {
        Ok(violations)
    } else {
        for v in violations {
            println!("::error::{v}");
        }
        Err(errors.join("\n"))
    }
}

fn run_check(project: &Project, check: &str) -> Result<Vec<String>, String> {
    match check {
        "diff-coverage" => diff_coverage(project),
        "red-on-base" => red_on_base(project),
        "mutants" => mutants(project),
        _ => Err(USAGE.to_string()),
    }
}

fn diff_coverage(p: &Project) -> Result<Vec<String>, String> {
    let changed = p.changed_implementation();
    if changed.is_empty() {
        println!("実装の変更がないため、検査しない");
        return Ok(Vec::new());
    }
    let tmp = TempDir::new()?;
    let path = tmp.path().join("lcov.info");
    let out = shell(
        &p.dir,
        &p.config.coverage_command,
        &[("TEST_GATE_LCOV", &path)],
    )?;
    if !out.status.success() {
        return Err(format!(
            "カバレッジのコマンドが失敗した ({})\n{}{}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("lcov を読めない ({e})"))?;
    let report = relative_to(&lcov::parse(&text), &p.dir);
    let uncovered = coverage::uncovered_lines(&changed, &report, &p.scope);
    println!(
        "変更した実装の行のうち、テストで実行されていない行 {} 件",
        uncovered.len()
    );
    Ok(uncovered
        .into_iter()
        .map(|(f, l)| format!("{}:{l} がテストで実行されていない", p.shown(&f)))
        .collect())
}

/// lcov のパスを、プロジェクトからの相対パスにそろえる。
fn relative_to(report: &Lcov, dir: &Path) -> Lcov {
    let mut out = Lcov::new();
    for (file, hits) in report {
        let path = Path::new(file);
        let relative = if path.is_absolute() {
            let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            match canonical.strip_prefix(dir) {
                Ok(r) => r.to_string_lossy().into_owned(),
                Err(_) => continue,
            }
        } else {
            file.trim_start_matches("./").to_string()
        };
        let merged: &mut BTreeMap<u32, u64> = out.entry(relative).or_default();
        for (line, n) in hits {
            *merged.entry(*line).or_default() += n;
        }
    }
    out
}

fn red_on_base(p: &Project) -> Result<Vec<String>, String> {
    let files = changed_files(&p.diff);
    let implementation: Vec<String> = files
        .iter()
        .filter(|f| p.scope.is_implementation(f))
        .cloned()
        .collect();
    if implementation.is_empty() {
        println!("実装の変更がないため、検査しない");
        return Ok(Vec::new());
    }
    let tests: Vec<String> = files
        .iter()
        .filter(|f| p.scope.is_test(f))
        .cloned()
        .collect();
    // どちらのツリーも head から作り、テストの実行に使う設定などは head のものを使う。
    // base のツリーは、変更した実装とテストを base に戻したもの。組み合わせたツリーは、実装だけを戻したもの
    let tmp = TempDir::new()?;
    let base_tree = Worktree::add(&p.dir, tmp.path().join("base"), "HEAD")?;
    restore(p, base_tree.path(), implementation.iter().chain(&tests))?;
    let mixed_tree = Worktree::add(&p.dir, tmp.path().join("mixed"), "HEAD")?;
    restore(p, mixed_tree.path(), &implementation)?;
    let head = test_results(p, &p.dir, &tmp.path().join("head.xml"))?
        .ok_or("head でテストの結果が得られない")?;
    let base = test_results(
        p,
        &base_tree.path().join(&p.prefix),
        &tmp.path().join("base.xml"),
    )?
    .ok_or("base でテストの結果が得られない")?;
    let mixed = test_results(
        p,
        &mixed_tree.path().join(&p.prefix),
        &tmp.path().join("mixed.xml"),
    )?;
    let new = red::new_tests(&head, &base);
    for name in &new {
        let state = match mixed.as_ref().and_then(|m| m.get(name)) {
            Some(o) => format!("{o:?}"),
            None => "結果なし(ビルドの失敗など)".to_string(),
        };
        println!("新しいテスト {name} の base の実装での結果 {state}");
    }
    Ok(red::violations(true, &new, mixed.as_ref()))
}

/// 作業ツリー `tree` の `files`(プロジェクトからの相対パス)を、base の内容に戻す。base にないファイルは消す。
fn restore<'a>(
    p: &Project,
    tree: &Path,
    files: impl IntoIterator<Item = &'a String>,
) -> Result<(), String> {
    for file in files {
        let path = p.shown(file);
        if git(
            tree,
            &["cat-file", "-e", &format!("{}:{path}", p.merge_base)],
        )
        .is_ok()
        {
            git(tree, &["checkout", &p.merge_base, "--", &path])?;
        } else {
            let _ = std::fs::remove_file(tree.join(&path));
        }
    }
    Ok(())
}

/// テストのコマンドを実行し、JUnit XML を読む。書き出されなければ `None`。
fn test_results(
    p: &Project,
    dir: &Path,
    junit_path: &Path,
) -> Result<Option<BTreeMap<String, junit::Outcome>>, String> {
    shell(
        dir,
        &p.config.test_command,
        &[("TEST_GATE_JUNIT", junit_path)],
    )?;
    match std::fs::read_to_string(junit_path) {
        Ok(xml) => junit::parse(&xml).map(Some),
        Err(_) => Ok(None),
    }
}

fn mutants(p: &Project) -> Result<Vec<String>, String> {
    let changed = p.changed_implementation();
    if changed.is_empty() {
        println!("実装の変更がないため、検査しない");
        return Ok(Vec::new());
    }
    let adapter = adapters::for_tool(p.config.mutants.tool, &p.dir);
    let files: Vec<String> = changed.keys().cloned().collect();
    let candidates = adapter.list(&files)?;
    let selected = mutants::select(&candidates, &changed, p.config.mutants.max);
    println!(
        "変更した行のミュータント {} 件から {} 件を試す",
        candidates.len(),
        selected.len()
    );
    if selected.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<String> = selected.iter().map(|m| m.id.clone()).collect();
    let survivors = adapter.survivors(&ids)?;
    Ok(selected
        .iter()
        .filter(|m| survivors.contains(&m.id))
        .map(|m| {
            format!(
                "{}:{} {} が生き残った。テストがこの変更を確かめていない",
                p.shown(&m.file),
                m.start_line,
                m.description
            )
        })
        .collect())
}
