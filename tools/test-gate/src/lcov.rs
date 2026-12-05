//! lcov の形式のカバレッジを読む。

use std::collections::BTreeMap;

/// ファイル(lcov に書かれたままのパス)ごとの、行ごとの実行回数。
pub type Lcov = BTreeMap<String, BTreeMap<u32, u64>>;

pub fn parse(text: &str) -> Lcov {
    let mut lcov = Lcov::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("SF:") {
            current = Some(path.to_string());
        } else if line == "end_of_record" {
            current = None;
        } else if let (Some(file), Some(data)) = (&current, line.strip_prefix("DA:")) {
            let mut fields = data.split(',');
            let line_no = fields.next().and_then(|s| s.parse().ok());
            let hits = fields.next().and_then(|s| s.parse::<u64>().ok());
            if let (Some(line_no), Some(hits)) = (line_no, hits) {
                *lcov
                    .entry(file.clone())
                    .or_default()
                    .entry(line_no)
                    .or_default() += hits;
            }
        }
    }
    lcov
}
