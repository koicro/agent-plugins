//! `git diff -U0` の出力を読む。

use std::collections::{BTreeMap, BTreeSet};

/// ファイルごとの、変更した行の番号。
pub type ChangedLines = BTreeMap<String, BTreeSet<u32>>;

/// head の側で追加、変更した行の番号を、ファイルごとに返す。削除だけの変更とファイルは含まない。
pub fn changed_lines(diff: &str) -> ChangedLines {
    let mut changed = ChangedLines::new();
    let mut current: Option<String> = None;
    for line in diff.lines() {
        if let Some(path) = line.strip_prefix("+++ ") {
            current = path.strip_prefix("b/").map(str::to_string);
        } else if let (Some(file), Some(hunk)) = (&current, line.strip_prefix("@@ ")) {
            let Some((start, count)) = new_range(hunk) else {
                continue;
            };
            if count > 0 {
                changed
                    .entry(file.clone())
                    .or_default()
                    .extend(start..start + count);
            }
        }
    }
    changed
}

/// 変更したファイル。追加、変更、削除したファイルを含む。
pub fn changed_files(diff: &str) -> BTreeSet<String> {
    let mut files = BTreeSet::new();
    for line in diff.lines() {
        let path = line
            .strip_prefix("--- a/")
            .or_else(|| line.strip_prefix("+++ b/"));
        if let Some(path) = path {
            files.insert(path.to_string());
        }
    }
    files
}

/// `@@ -a,b +c,d @@` の `+c,d` を読む。`d` がなければ 1 行。
fn new_range(hunk: &str) -> Option<(u32, u32)> {
    let new = hunk
        .split_whitespace()
        .find(|s| s.starts_with('+'))?
        .trim_start_matches('+');
    let (start, count) = match new.split_once(',') {
        Some((s, c)) => (s.parse().ok()?, c.parse().ok()?),
        None => (new.parse().ok()?, 1),
    };
    Some((start, count))
}
