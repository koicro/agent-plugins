//! 新しいテストが、base の実装に対して失敗するか。

use std::collections::{BTreeMap, BTreeSet};

use crate::junit::Outcome;

pub fn new_tests(
    head: &BTreeMap<String, Outcome>,
    base: &BTreeMap<String, Outcome>,
) -> BTreeSet<String> {
    head.keys()
        .filter(|name| !base.contains_key(*name))
        .cloned()
        .collect()
}

/// `mixed` は、head のテストと base の実装を組み合わせたツリーでの結果。結果がない(ビルドに
/// 失敗したなど)ときは `None` で、新しいテストはすべて失敗したとみなす。新しいテストが結果に
/// 現れない場合も同じ。
pub fn violations(
    implementation_changed: bool,
    new: &BTreeSet<String>,
    mixed: Option<&BTreeMap<String, Outcome>>,
) -> Vec<String> {
    if !implementation_changed {
        return Vec::new();
    }
    if new.is_empty() {
        return vec!["実装を変えたのに、新しいテストがない".to_string()];
    }
    let Some(mixed) = mixed else {
        return Vec::new();
    };
    new.iter()
        .filter_map(|name| match mixed.get(name) {
            Some(Outcome::Passed) => Some(format!("{name} が base の実装でも成功した")),
            Some(Outcome::Skipped) => Some(format!(
                "{name} がスキップされていて、失敗することを確かめられない"
            )),
            _ => None,
        })
        .collect()
}
