//! 変更した実装の行が、テストで実行されているか。

use crate::diff::ChangedLines;
use crate::lcov::Lcov;
use crate::scope::Scope;

/// 変更した実装の行のうち、実行回数が 0 の行。lcov に載っていない行(コードでない行)は判定しない。
/// `lcov` のパスは、`changed` と同じくプロジェクトからの相対パスにそろえておく。
pub fn uncovered_lines(changed: &ChangedLines, lcov: &Lcov, scope: &Scope) -> Vec<(String, u32)> {
    let mut uncovered = Vec::new();
    for (file, lines) in changed {
        if !scope.is_implementation(file) {
            continue;
        }
        let Some(hits) = lcov.get(file) else { continue };
        for line in lines {
            if hits.get(line) == Some(&0) {
                uncovered.push((file.clone(), *line));
            }
        }
    }
    uncovered
}
