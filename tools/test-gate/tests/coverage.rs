use std::collections::{BTreeMap, BTreeSet};

use test_gate::coverage::uncovered_lines;
use test_gate::scope::Scope;

fn scope() -> Scope {
    Scope::new(&["src/**".to_string()], &["tests/**".to_string()]).unwrap()
}

fn changed(items: &[(&str, &[u32])]) -> BTreeMap<String, BTreeSet<u32>> {
    items
        .iter()
        .map(|(f, ls)| (f.to_string(), ls.iter().copied().collect()))
        .collect()
}

fn lcov(items: &[(&str, &[(u32, u64)])]) -> BTreeMap<String, BTreeMap<u32, u64>> {
    items
        .iter()
        .map(|(f, ls)| (f.to_string(), ls.iter().copied().collect()))
        .collect()
}

#[test]
fn changed_line_with_no_hits_is_uncovered() {
    let report = lcov(&[("src/a.rs", &[(1, 1), (2, 0), (3, 0)])]);
    assert_eq!(
        uncovered_lines(&changed(&[("src/a.rs", &[1, 2])]), &report, &scope()),
        vec![("src/a.rs".to_string(), 2)]
    );
}

#[test]
fn lines_without_coverage_information_are_not_judged() {
    let report = lcov(&[("src/a.rs", &[(1, 1)])]);
    assert!(
        uncovered_lines(
            &changed(&[("src/a.rs", &[5]), ("src/b.rs", &[1])]),
            &report,
            &scope()
        )
        .is_empty()
    );
}

#[test]
fn changes_outside_implementation_are_not_judged() {
    let report = lcov(&[("tests/a.rs", &[(1, 0)])]);
    assert!(uncovered_lines(&changed(&[("tests/a.rs", &[1])]), &report, &scope()).is_empty());
}
