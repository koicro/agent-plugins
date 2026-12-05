use test_gate::adapters::cargo_mutants::{parse_list, parse_outcomes, regex_for};
use test_gate::mutants::Mutant;

const LIST: &str = r#"[
  {"file": "src/lib.rs", "name": "src/lib.rs:6:7: replace * with + in double",
   "span": {"start": {"line": 6, "column": 7}, "end": {"line": 6, "column": 8}}},
  {"file": "src/lib.rs", "name": "src/lib.rs:2:5: replace label -> &'static str with \"\"",
   "span": {"start": {"line": 2, "column": 5}, "end": {"line": 2, "column": 45}}}
]"#;

#[test]
fn listed_mutants_are_read_with_their_lines() {
    assert_eq!(
        parse_list(LIST).unwrap()[0],
        Mutant {
            id: "src/lib.rs:6:7: replace * with + in double".to_string(),
            file: "src/lib.rs".to_string(),
            start_line: 6,
            end_line: 6,
            description: "replace * with + in double".to_string(),
        }
    );
}

#[test]
fn only_missed_mutants_survive() {
    let outcomes = r#"{"outcomes": [
      {"scenario": "Baseline", "summary": "Success"},
      {"scenario": {"Mutant": {"name": "a"}}, "summary": "MissedMutant"},
      {"scenario": {"Mutant": {"name": "b"}}, "summary": "CaughtMutant"},
      {"scenario": {"Mutant": {"name": "c"}}, "summary": "Timeout"},
      {"scenario": {"Mutant": {"name": "d"}}, "summary": "Unviable"}
    ]}"#;
    assert_eq!(parse_outcomes(outcomes).unwrap(), ["a"]);
}

#[test]
fn regex_matches_exactly_the_given_names() {
    let names = [
        "src/lib.rs:6:7: replace * with + in double".to_string(),
        "src/a.rs:1:1: replace f -> Option<(u8, [u8])> with None".to_string(),
    ];
    assert_eq!(
        regex_for(&names),
        r"^(?:src/lib\.rs:6:7: replace \* with \+ in double|src/a\.rs:1:1: replace f \-> Option<\(u8, \[u8\]\)> with None)$"
    );
}
