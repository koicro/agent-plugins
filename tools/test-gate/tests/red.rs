use std::collections::{BTreeMap, BTreeSet};

use test_gate::junit::Outcome::{self, *};
use test_gate::red::{new_tests, violations};

fn results(items: &[(&str, Outcome)]) -> BTreeMap<String, Outcome> {
    items.iter().map(|(n, o)| (n.to_string(), *o)).collect()
}

fn names(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn tests_only_in_head_are_new() {
    let head = results(&[("a", Passed), ("b", Passed), ("c", Skipped)]);
    let base = results(&[("a", Passed)]);
    assert_eq!(new_tests(&head, &base), names(&["b", "c"]));
}

#[test]
fn new_tests_failing_or_missing_in_the_mixed_tree_pass() {
    let mixed = results(&[("x", Failed), ("old", Passed)]);
    assert!(violations(true, &names(&["x", "y"]), Some(&mixed)).is_empty());
}

#[test]
fn no_results_from_the_mixed_tree_count_as_failing() {
    assert!(violations(true, &names(&["x"]), None).is_empty());
}

#[test]
fn changed_implementation_without_new_tests_is_a_violation() {
    let v = violations(true, &names(&[]), None);
    assert_eq!(v.len(), 1);
    assert!(v[0].contains("新しいテストがない"), "{v:?}");
}

#[test]
fn new_test_passing_on_base_is_a_violation() {
    let v = violations(
        true,
        &names(&["x", "y"]),
        Some(&results(&[("x", Failed), ("y", Passed)])),
    );
    assert_eq!(v.len(), 1);
    assert!(
        v[0].contains("y") && v[0].contains("base の実装でも成功した"),
        "{v:?}"
    );
}

#[test]
fn skipped_new_test_is_a_violation() {
    let v = violations(true, &names(&["x"]), Some(&results(&[("x", Skipped)])));
    assert_eq!(v.len(), 1);
    assert!(v[0].contains("スキップ"), "{v:?}");
}

#[test]
fn unchanged_implementation_has_no_requirement() {
    assert!(violations(false, &names(&[]), None).is_empty());
}
