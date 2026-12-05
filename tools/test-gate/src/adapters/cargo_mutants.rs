//! Rust の cargo-mutants。

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use serde_json::Value;

use crate::diff::ChangedLines;
use crate::git::{TempDir, output};
use crate::mutants::{Adapter, Mutant};

#[derive(Deserialize)]
struct Listed {
    file: String,
    name: String,
    span: Span,
}

#[derive(Deserialize)]
struct Span {
    start: Pos,
    end: Pos,
}

#[derive(Deserialize)]
struct Pos {
    line: u32,
}

/// `cargo mutants --list --json` の出力を読む。
pub fn parse_list(json: &str) -> Result<Vec<Mutant>, String> {
    let listed: Vec<Listed> =
        serde_json::from_str(json).map_err(|e| format!("cargo mutants の一覧を読めない ({e})"))?;
    Ok(listed
        .into_iter()
        .map(|l| Mutant {
            description: l
                .name
                .split_once(": ")
                .map_or(l.name.clone(), |(_, d)| d.to_string()),
            id: l.name,
            file: l.file,
            start_line: l.span.start.line,
            end_line: l.span.end.line,
        })
        .collect())
}

/// `mutants.out/outcomes.json` から、生き残った(MissedMutant)ミュータントの名前を返す。
pub fn parse_outcomes(json: &str) -> Result<Vec<String>, String> {
    let v: Value =
        serde_json::from_str(json).map_err(|e| format!("cargo mutants の結果を読めない ({e})"))?;
    let outcomes = v["outcomes"]
        .as_array()
        .ok_or("cargo mutants の結果に outcomes がない")?;
    Ok(outcomes
        .iter()
        .filter(|o| o["summary"] == "MissedMutant")
        .filter_map(|o| o["scenario"]["Mutant"]["name"].as_str().map(str::to_string))
        .collect())
}

/// `names` のどれかと完全に一致する正規表現。
pub fn regex_for(names: &[String]) -> String {
    let escaped: Vec<String> = names.iter().map(|n| escape(n)).collect();
    format!("^(?:{})$", escaped.join("|"))
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if r"\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub struct CargoMutants {
    project: PathBuf,
}

impl CargoMutants {
    pub fn new(project: &Path) -> CargoMutants {
        CargoMutants {
            project: project.to_path_buf(),
        }
    }

    fn cargo_mutants(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new("cargo");
        cmd.arg("mutants").args(args).current_dir(&self.project);
        cmd
    }
}

impl Adapter for CargoMutants {
    fn list(&self, changed: &ChangedLines) -> Result<Vec<Mutant>, String> {
        let mut args = vec!["--list", "--json"];
        for f in changed.keys() {
            args.extend(["--file", f]);
        }
        let out = output(&mut self.cargo_mutants(&args))?;
        if !out.status.success() {
            return Err(format!(
                "cargo mutants --list が失敗した\n{}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        parse_list(&String::from_utf8_lossy(&out.stdout))
    }

    fn survivors(&self, ids: &[String]) -> Result<Vec<String>, String> {
        let tmp = TempDir::new()?;
        let re = regex_for(ids);
        let out_dir = tmp.path().to_string_lossy().into_owned();
        // テストがクレートの外のファイルを参照していても動くよう、複製せずにソースのツリーの上で変異させる
        let out =
            output(&mut self.cargo_mutants(&["--in-place", "--re", &re, "--output", &out_dir]))?;
        // 0 はすべて検出、2 は生き残りあり、3 は時間切れあり。それ以外は実行の失敗
        if !matches!(out.status.code(), Some(0 | 2 | 3)) {
            return Err(format!(
                "cargo mutants が失敗した ({})\n{}{}",
                out.status,
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        let outcomes = tmp.path().join("mutants.out").join("outcomes.json");
        let text = std::fs::read_to_string(&outcomes)
            .map_err(|e| format!("{} を読めない ({e})", outcomes.display()))?;
        parse_outcomes(&text)
    }
}
