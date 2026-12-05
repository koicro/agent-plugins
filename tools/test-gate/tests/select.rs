use std::collections::{BTreeMap, BTreeSet};

use test_gate::mutants::{Mutant, select};

fn m(id: &str, file: &str, start: u32, end: u32) -> Mutant {
    Mutant {
        id: id.to_string(),
        file: file.to_string(),
        start_line: start,
        end_line: end,
        description: format!("mutate {id}"),
    }
}

fn changed(items: &[(&str, &[u32])]) -> BTreeMap<String, BTreeSet<u32>> {
    items
        .iter()
        .map(|(f, ls)| (f.to_string(), ls.iter().copied().collect()))
        .collect()
}

fn ids(selected: &[Mutant]) -> Vec<&str> {
    selected.iter().map(|m| m.id.as_str()).collect()
}

#[test]
fn only_mutants_overlapping_changed_lines_are_selected() {
    let candidates = [
        m("a", "x.rs", 1, 1),
        m("b", "x.rs", 2, 4),
        m("c", "y.rs", 3, 3),
    ];
    let selected = select(&candidates, &changed(&[("x.rs", &[3])]), 10);
    assert_eq!(ids(&selected), ["b"]);
}

#[test]
fn one_mutant_is_selected_per_line() {
    let candidates = [
        m("b", "x.rs", 5, 5),
        m("a", "x.rs", 5, 5),
        m("c", "x.rs", 6, 6),
    ];
    let selected = select(&candidates, &changed(&[("x.rs", &[5, 6])]), 10);
    assert_eq!(ids(&selected), ["a", "c"]);
}

#[test]
fn at_most_max_mutants_are_selected_spread_over_the_change() {
    let candidates: Vec<Mutant> = (1..=10)
        .map(|l| m(&format!("m{l:02}"), "x.rs", l, l))
        .collect();
    let lines: Vec<u32> = (1..=10).collect();
    let selected = select(&candidates, &changed(&[("x.rs", &lines)]), 3);
    assert_eq!(ids(&selected), ["m01", "m04", "m07"]);
}

#[test]
fn selection_does_not_depend_on_candidate_order() {
    let mut candidates: Vec<Mutant> = (1..=10)
        .map(|l| m(&format!("m{l:02}"), "x.rs", l, l))
        .collect();
    let lines: Vec<u32> = (1..=10).collect();
    let first = select(&candidates, &changed(&[("x.rs", &lines)]), 3);
    candidates.reverse();
    assert_eq!(select(&candidates, &changed(&[("x.rs", &lines)]), 3), first);
}

#[test]
fn a_mutant_spanning_several_changed_lines_counts_once() {
    let candidates = [m("body", "x.rs", 2, 4)];
    let selected = select(&candidates, &changed(&[("x.rs", &[2, 3, 4])]), 10);
    assert_eq!(ids(&selected), ["body"]);
}
