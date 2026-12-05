use test_gate::scope::Scope;

fn scope(implementation: &[&str], tests: &[&str]) -> Scope {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    Scope::new(&s(implementation), &s(tests)).unwrap()
}

#[test]
fn implementation_matches_its_globs() {
    let s = scope(&["src/**"], &["tests/**"]);
    assert!(s.is_implementation("src/lib.rs"));
    assert!(s.is_implementation("src/a/b.rs"));
    assert!(!s.is_implementation("tests/a.rs"));
    assert!(!s.is_implementation("README.md"));
}

#[test]
fn tests_inside_implementation_globs_are_not_implementation() {
    let s = scope(&["**/*.go"], &["**/*_test.go"]);
    assert!(s.is_implementation("pkg/a.go"));
    assert!(!s.is_implementation("pkg/a_test.go"));
}

#[test]
fn invalid_glob_is_an_error() {
    assert!(Scope::new(&["src/[".to_string()], &[]).is_err());
}

#[test]
fn tests_match_their_globs() {
    let s = scope(&["**/*.go"], &["**/*_test.go"]);
    assert!(s.is_test("pkg/a_test.go"));
    assert!(!s.is_test("pkg/a.go"));
}
