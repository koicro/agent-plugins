//! test-gate <diff-coverage|red-on-base|mutants|all> --project <ディレクトリ> [--base <base のコミット>] [--config <設定のファイル>]
//!
//! `--base` を省くと origin/HEAD(リモートの既定のブランチ)を使う。`--config` を省くと、`--project` があれば
//! プロジェクトの test-gate.toml を使う。`--project` もなければ、利用者の設定
//! (`~/.config/test-gate/<origin のホスト>/<パス>.toml`)、リポジトリのルートの test-gate.toml の順に探し、
//! 設定の `project` をプロジェクトとする。
//! 終了コードは、0 が違反なし、1 が違反あり、2 が検査を実行できなかったこと。

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use test_gate::config::{Config, user_config_dir, user_config_name};
use test_gate::diff::{ChangedLines, changed_files, changed_lines};
use test_gate::git::{TempDir, Worktree, git, shell};
use test_gate::lcov::Lcov;
use test_gate::scope::Scope;
use test_gate::{adapters, coverage, junit, lcov, mutants, red};

const USAGE: &str = "使い方 test-gate <diff-coverage|red-on-base|mutants|all> [--project <ディレクトリ>] [--base <base のコミット>] [--config <設定のファイル>]";
const CHECKS: [&str; 3] = ["diff-coverage", "red-on-base", "mutants"];

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("hook") {
        return hook();
    }
    let report = run().unwrap_or_else(|e| Report {
        violations: Vec::new(),
        errors: vec![e],
    });
    for v in &report.violations {
        println!("::error::{v}");
    }
    for e in &report.errors {
        eprintln!("test-gate: {e}");
    }
    ExitCode::from(report.exit_code())
}

/// Claude Code の PreToolUse の hook。Bash のコマンドの `git push` の前に、すべての検査を実行する。
///
/// 標準入力で hook の入力(JSON)を受け取り、判定を JSON で標準出力に書く。終了コードは常に 0。
/// - push でない、または設定のないリポジトリなら、何も書かない(通常の許可の流れに任せる)
/// - 違反があれば、push を止める(`permissionDecision: "deny"`)。理由は Claude Code に伝わる
/// - 検査を実行できなければ、止めずに、警告を Claude Code(`additionalContext`)と利用者(`systemMessage`)に伝える
fn hook() -> ExitCode {
    let mut input = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut input);
    let output = match hook_output(&input) {
        Ok(o) => o,
        Err(e) => warning(&[format!("hook の入力を読めない ({e})")]),
    };
    if let Some(o) = output {
        println!("{o}");
    }
    ExitCode::SUCCESS
}

fn hook_output(input: &str) -> Result<Option<serde_json::Value>, String> {
    let input: serde_json::Value = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let Some(command) = input["tool_input"]["command"].as_str() else {
        return Ok(None);
    };
    let cwd = PathBuf::from(input["cwd"].as_str().unwrap_or("."));
    let mut report = Report {
        violations: Vec::new(),
        errors: Vec::new(),
    };
    let mut checked = 0;
    for dir in test_gate::push::pushes(command) {
        let dir = cwd.join(dir);
        let located = match find_config(&dir) {
            Ok(Ok((root, path))) => read_config(&path).map(|config| Located {
                dir: root.join(config.project.as_deref().unwrap_or(".")),
                config,
            }),
            // 設定がなければ、検査の対象にしていない
            Ok(Err(_)) => continue,
            Err(e) => Err(e),
        };
        checked += 1;
        match located.and_then(|l| Project::open(l, None)) {
            Ok(project) => {
                let r = check_all(&project);
                report.violations.extend(r.violations);
                report.errors.extend(r.errors);
            }
            Err(e) => report.errors.push(e),
        }
    }
    if checked == 0 {
        return Ok(None);
    }
    Ok(Some(if !report.violations.is_empty() {
        let mut reason = format!(
            "test-gate の検査で違反が見つかったため、push を止めた。テストを足すか直して、コミットしてから push し直す。\n{}",
            report.violations.join("\n")
        );
        if !report.errors.is_empty() {
            reason.push_str(&format!(
                "\n実行できなかった検査\n{}",
                report.errors.join("\n")
            ));
        }
        serde_json::json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": reason,
            }
        })
    } else if !report.errors.is_empty() {
        warning(&report.errors).unwrap_or_default()
    } else {
        serde_json::json!({"systemMessage": "test-gate の検査に通った"})
    }))
}

/// 検査を実行できなかったときの出力。push は止めない。
fn warning(errors: &[String]) -> Option<serde_json::Value> {
    let text = format!(
        "test-gate の検査の一部またはすべてを実行できなかったため、検査せずに push を通した。\n{}",
        errors.join("\n")
    );
    Some(serde_json::json!({
        "systemMessage": text,
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "additionalContext": text,
        }
    }))
}

/// 検査の結果。違反と、実行できなかった検査の理由。
struct Report {
    violations: Vec<String>,
    errors: Vec<String>,
}

impl Report {
    /// 違反があれば 1。一部の検査を実行できなくても、違反を見逃さないよう違反を優先する。
    fn exit_code(&self) -> u8 {
        if !self.violations.is_empty() {
            1
        } else if !self.errors.is_empty() {
            2
        } else {
            0
        }
    }
}

/// 検査の対象のプロジェクトのディレクトリと、その設定。
struct Located {
    dir: PathBuf,
    config: Config,
}

fn read_config(path: &Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("{} を読めない ({e})", path.display()))?;
    Config::from_toml(&text).map_err(|e| format!("{} が正しくない ({e})", path.display()))
}

/// `start` を含むリポジトリの設定を探す。利用者の設定(origin の URL から決まる名前)、リポジトリのルートの
/// `test-gate.toml` の順。見つからなければ、探した場所を返す。
fn find_config(start: &Path) -> Result<Result<(PathBuf, PathBuf), Vec<PathBuf>>, String> {
    let root = PathBuf::from(git(start, &["rev-parse", "--show-toplevel"])?.trim());
    let mut candidates = Vec::new();
    let remote = git(&root, &["config", "--get", "remote.origin.url"]).unwrap_or_default();
    if let (Some(dir), Some(name)) = (user_config_dir(), user_config_name(remote.trim())) {
        candidates.push(dir.join(name));
    }
    candidates.push(root.join("test-gate.toml"));
    Ok(match candidates.iter().find(|c| c.is_file()) {
        Some(c) => Ok((root, c.clone())),
        None => Err(candidates),
    })
}

/// 引数からプロジェクトと設定を決める。`project` を省くと、カレントディレクトリのリポジトリの設定を探し、
/// 設定の `project`(省くとリポジトリのルート)をプロジェクトとする。
fn locate(project: Option<&str>, config: Option<&str>) -> Result<Located, String> {
    if let Some(dir) = project {
        let dir = PathBuf::from(dir);
        let path = config.map_or_else(|| dir.join("test-gate.toml"), PathBuf::from);
        return Ok(Located {
            config: read_config(&path)?,
            dir,
        });
    }
    let cwd =
        std::env::current_dir().map_err(|e| format!("カレントディレクトリが分からない ({e})"))?;
    let (root, path) = match config {
        Some(c) => (
            PathBuf::from(git(&cwd, &["rev-parse", "--show-toplevel"])?.trim()),
            PathBuf::from(c),
        ),
        None => find_config(&cwd)?.map_err(|candidates| {
            let list: Vec<String> = candidates.iter().map(|c| c.display().to_string()).collect();
            format!(
                "設定が見つからない。--project と --config で指定するか、次のどれかに置く\n{}",
                list.join("\n")
            )
        })?,
    };
    let config = read_config(&path)?;
    Ok(Located {
        dir: root.join(config.project.as_deref().unwrap_or(".")),
        config,
    })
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
    fn open(located: Located, base: Option<&str>) -> Result<Project, String> {
        let Located { dir, config } = located;
        let dir = std::fs::canonicalize(&dir)
            .map_err(|e| format!("{} を開けない ({e})", dir.display()))?;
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

fn run() -> Result<Report, String> {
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
    let project = Project::open(locate(flag("--project"), flag("--config"))?, flag("--base"))?;
    if check != "all" {
        return Ok(match run_check(&project, check) {
            Ok(violations) => Report {
                violations,
                errors: Vec::new(),
            },
            Err(e) => Report {
                violations: Vec::new(),
                errors: vec![e],
            },
        });
    }
    Ok(check_all(&project))
}

/// すべての検査を最後まで実行し、違反と実行できなかった検査をまとめる。
fn check_all(project: &Project) -> Report {
    let mut report = Report {
        violations: Vec::new(),
        errors: Vec::new(),
    };
    for check in CHECKS {
        eprintln!("== {check}");
        match run_check(project, check) {
            Ok(v) => report
                .violations
                .extend(v.into_iter().map(|v| format!("{check} {v}"))),
            Err(e) => report.errors.push(format!("{check} {e}")),
        }
    }
    report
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
        eprintln!("実装の変更がないため、検査しない");
        return Ok(Vec::new());
    }
    let tmp = TempDir::new()?;
    let path = tmp.path().join("lcov.info");
    let out = shell(
        &p.dir,
        &p.config.coverage_command,
        &[("TEST_GATE_LCOV", path.as_os_str())],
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
    eprintln!(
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
        eprintln!("実装の変更がないため、検査しない");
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
    let trees = Trees {
        head: p.dir.clone(),
        base: base_tree.path().join(&p.prefix),
        mixed: mixed_tree.path().join(&p.prefix),
        junit: tmp.path().to_path_buf(),
    };
    let narrowed = match &p.config.test_files_command {
        Some(command) if tests.iter().any(|f| p.dir.join(f).is_file()) => {
            eprintln!("変更したテストのファイルにあるテストだけを実行する");
            red_results(
                p,
                &trees,
                &Selection::Files {
                    command,
                    files: &tests,
                },
            )?
        }
        _ => None,
    };
    // 新しいテストが見つからなければ、変更したファイルの外にあるかもしれないので、すべて実行して判定する
    let RedResults { new, mixed } = match narrowed {
        Some(found) if !found.new.is_empty() => found,
        narrowed => {
            if narrowed.is_some() {
                eprintln!(
                    "変更したテストのファイルに新しいテストがないため、テストをすべて実行する"
                );
            }
            red_results(p, &trees, &Selection::All)?.ok_or("テストの結果が得られない")?
        }
    };
    for name in &new {
        let state = match mixed.as_ref().and_then(|m| m.get(name)) {
            Some(o) => format!("{o:?}"),
            None => "結果なし(ビルドの失敗など)".to_string(),
        };
        eprintln!("新しいテスト {name} の base の実装での結果 {state}");
    }
    Ok(red::violations(true, &new, mixed.as_ref()))
}

type Results = BTreeMap<String, junit::Outcome>;

/// head と base のテストを比べた新しいテストと、組み合わせたツリーでの結果。
struct RedResults {
    new: BTreeSet<String>,
    /// 結果がない(ビルドの失敗など)、または新しいテストがなく実行しなかったときは `None`
    mixed: Option<Results>,
}

/// red-on-base でテストを実行するディレクトリ(プロジェクトのディレクトリ)と、JUnit XML を書き出す場所。
struct Trees {
    head: PathBuf,
    base: PathBuf,
    mixed: PathBuf,
    junit: PathBuf,
}

/// どのテストを実行するか。
enum Selection<'a> {
    All,
    /// `files`(プロジェクトからの相対パス)のうち、ツリーにあるファイルのテストだけを `command` で実行する
    Files {
        command: &'a str,
        files: &'a [String],
    },
}

/// テストを実行して、新しいテストと組み合わせたツリーでの結果を得る。新しいテストがなければ、
/// 組み合わせたツリーではテストを実行しない。
/// テストをすべて実行して head か base の結果が得られなければエラー。ファイルを絞ったときは `None`。
fn red_results(
    p: &Project,
    trees: &Trees,
    selection: &Selection,
) -> Result<Option<RedResults>, String> {
    let missing = |tree: &str| match selection {
        Selection::All => Err(format!("{tree} でテストの結果が得られない")),
        Selection::Files { .. } => {
            eprintln!("変更したテストのファイルを実行して、{tree} でテストの結果が得られなかった");
            Ok(None)
        }
    };
    let Some(head) = test_results(p, &trees.head, &trees.junit.join("head.xml"), selection)? else {
        return missing("head");
    };
    let Some(base) = test_results(p, &trees.base, &trees.junit.join("base.xml"), selection)? else {
        return missing("base");
    };
    let new = red::new_tests(&head, &base);
    if new.is_empty() {
        return Ok(Some(RedResults { new, mixed: None }));
    }
    let mixed = test_results(p, &trees.mixed, &trees.junit.join("mixed.xml"), selection)?;
    Ok(Some(RedResults { new, mixed }))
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
/// ファイルを絞ったときに、ツリーにそのファイルが 1 つもなければ、実行せずにテストがないとする。
fn test_results(
    p: &Project,
    dir: &Path,
    junit_path: &Path,
    selection: &Selection,
) -> Result<Option<Results>, String> {
    // 前の実行の結果を、この実行の結果と取り違えないようにする
    let _ = std::fs::remove_file(junit_path);
    match selection {
        Selection::All => {
            shell(
                dir,
                &p.config.test_command,
                &[("TEST_GATE_JUNIT", junit_path.as_os_str())],
            )?;
        }
        Selection::Files { command, files } => {
            let present: Vec<&str> = files
                .iter()
                .filter(|f| dir.join(f).is_file())
                .map(String::as_str)
                .collect();
            if present.is_empty() {
                return Ok(Some(Results::new()));
            }
            shell(
                dir,
                command,
                &[
                    ("TEST_GATE_JUNIT", junit_path.as_os_str()),
                    ("TEST_GATE_TEST_FILES", OsStr::new(&present.join("\n"))),
                ],
            )?;
        }
    }
    match std::fs::read_to_string(junit_path) {
        Ok(xml) => junit::parse(&xml).map(Some),
        Err(_) => Ok(None),
    }
}

fn mutants(p: &Project) -> Result<Vec<String>, String> {
    let changed = p.changed_implementation();
    if changed.is_empty() {
        eprintln!("実装の変更がないため、検査しない");
        return Ok(Vec::new());
    }
    let adapter = adapters::for_tool(p.config.mutants.tool, &p.dir);
    let candidates = adapter.list(&changed)?;
    let selected = mutants::select(&candidates, &changed, p.config.mutants.max);
    eprintln!(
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
