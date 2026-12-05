//! ミューテーションテストの、言語に依存しない部分。

use std::collections::BTreeMap;

use crate::diff::ChangedLines;

/// アダプタが返すミュータント。`file` はプロジェクトからの相対パス、行の範囲は両端を含む。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mutant {
    pub id: String,
    pub file: String,
    pub start_line: u32,
    pub end_line: u32,
    pub description: String,
}

/// 言語ごとの、ミューテーションテストの道具の呼び出し。
pub trait Adapter {
    /// 変更した行 `changed` と重なりうるミュータントの候補。重ならないものを含んでもよい。
    fn list(&self, changed: &ChangedLines) -> Result<Vec<Mutant>, String>;
    /// `ids` のミュータントを試し、生き残ったものの id を返す。
    fn survivors(&self, ids: &[String]) -> Result<Vec<String>, String>;
}

/// 試すミュータントを選ぶ。変更した行と重なるものだけを対象に、行ごとに 1 つ、全体で `max` 個まで。
/// 多すぎるときは、ファイルと行の順に並べて等間隔に選ぶ。候補の並び順によらず同じ結果になる。
pub fn select(candidates: &[Mutant], changed: &ChangedLines, max: usize) -> Vec<Mutant> {
    let mut per_line: BTreeMap<(String, u32), &Mutant> = BTreeMap::new();
    for m in candidates {
        let Some(lines) = changed.get(&m.file) else {
            continue;
        };
        let Some(line) = lines.range(m.start_line..=m.end_line).next() else {
            continue;
        };
        per_line
            .entry((m.file.clone(), *line))
            .and_modify(|current| {
                if m.id < current.id {
                    *current = m;
                }
            })
            .or_insert(m);
    }
    // 1 つのミュータントは、範囲の中で最初に変更した行だけに数える
    let mut chosen: Vec<&Mutant> = per_line.into_values().collect();
    let n = chosen.len();
    if n > max {
        chosen = (0..max).map(|i| chosen[i * n / max]).collect();
    }
    chosen.into_iter().cloned().collect()
}
