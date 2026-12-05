use test_gate::junit::{Outcome, parse};

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuites>
  <testsuite name="s">
    <testcase classname="pkg::a" name="passes" time="0.1"/>
    <testcase classname="pkg::a" name="fails"><failure message="boom">trace</failure></testcase>
    <testcase classname="pkg::a" name="errors"><error message="x"/></testcase>
    <testcase classname="pkg::a" name="skips"><skipped/></testcase>
    <testcase name="no_class"><system-out>ok</system-out></testcase>
  </testsuite>
</testsuites>"#;

#[test]
fn reads_outcome_of_each_test() {
    let results = parse(XML).unwrap();
    assert_eq!(results["pkg::a::passes"], Outcome::Passed);
    assert_eq!(results["pkg::a::fails"], Outcome::Failed);
    assert_eq!(results["pkg::a::errors"], Outcome::Failed);
    assert_eq!(results["pkg::a::skips"], Outcome::Skipped);
    assert_eq!(results["no_class"], Outcome::Passed);
    assert_eq!(results.len(), 5);
}

#[test]
fn a_single_testsuite_root_is_read() {
    let xml = r#"<testsuite name="s"><testcase classname="c" name="t"/></testsuite>"#;
    assert_eq!(parse(xml).unwrap()["c::t"], Outcome::Passed);
}

#[test]
fn a_failure_of_a_repeated_test_wins() {
    let xml = r#"<testsuite><testcase classname="c" name="t"><failure/></testcase><testcase classname="c" name="t"/></testsuite>"#;
    assert_eq!(parse(xml).unwrap()["c::t"], Outcome::Failed);
}

#[test]
fn broken_xml_is_an_error() {
    assert!(parse("<testsuite>").is_err());
}
