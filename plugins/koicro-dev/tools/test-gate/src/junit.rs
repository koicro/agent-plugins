//! JUnit XML の形式のテストの結果を読む。

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    Failed,
    Skipped,
}

/// テスト(`classname::name`、classname がなければ name)ごとの結果。
/// 同じテストが何度も現れたときは、失敗を優先する。
pub fn parse(xml: &str) -> Result<BTreeMap<String, Outcome>, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("JUnit XML を読めない ({e})"))?;
    let mut results = BTreeMap::new();
    for case in doc.descendants().filter(|n| n.has_tag_name("testcase")) {
        let name = case.attribute("name").unwrap_or_default();
        let id = match case.attribute("classname") {
            Some(class) if !class.is_empty() => format!("{class}::{name}"),
            _ => name.to_string(),
        };
        let child = |tag: &str| case.children().any(|c| c.has_tag_name(tag));
        let outcome = if child("failure") || child("error") {
            Outcome::Failed
        } else if child("skipped") {
            Outcome::Skipped
        } else {
            Outcome::Passed
        };
        let entry = results.entry(id).or_insert(outcome);
        if outcome == Outcome::Failed {
            *entry = Outcome::Failed;
        }
    }
    Ok(results)
}
