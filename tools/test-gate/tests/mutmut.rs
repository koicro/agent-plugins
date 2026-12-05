use std::collections::BTreeSet;

use test_gate::adapters::mutmut::{
    locate, might_be_in, only_mutate, parse_results, survived, untouched_functions,
};

#[test]
fn results_are_read_by_name() {
    let text = "\n    demo.x_label__mutmut_1: survived\n    demo.x_label__mutmut_2: killed\n    demo.xǁCǁm__mutmut_1: no tests\n";
    assert_eq!(
        parse_results(text),
        [
            ("demo.x_label__mutmut_1".to_string(), "survived".to_string()),
            ("demo.x_label__mutmut_2".to_string(), "killed".to_string()),
            ("demo.xǁCǁm__mutmut_1".to_string(), "no tests".to_string()),
        ]
    );
}

#[test]
fn survived_and_untested_mutants_survive() {
    assert!(survived("survived"));
    assert!(survived("no tests"));
    assert!(!survived("killed"));
    assert!(!survived("timeout"));
    assert!(!survived("not checked"));
}

#[test]
fn mutant_module_is_matched_against_changed_files() {
    assert!(might_be_in(
        "demo.x_double__mutmut_1",
        "src/demo/__init__.py"
    ));
    assert!(might_be_in("pkg.mod.x_f__mutmut_1", "src/pkg/mod.py"));
    assert!(might_be_in("pkg.mod.xǁCǁm__mutmut_1", "pkg/mod.py"));
    assert!(!might_be_in("pkg.other.x_f__mutmut_1", "src/pkg/mod.py"));
    assert!(!might_be_in("mod.x_f__mutmut_1", "src/pkg/othermod.py"));
}

const FILE: &str = "def label(n):\n    if n > 0:\n        return \"positive\"\n    return \"other\"\n\n\ndef double(x):\n    return x * 2\n";

#[test]
fn shown_diff_is_located_in_the_file() {
    let show = "# demo.x_double__mutmut_1: survived\n--- src/demo/__init__.py\n+++ src/demo/__init__.py\n@@ -1,2 +1,2 @@\n def double(x):\n-    return x * 2\n+    return x / 2\n";
    assert_eq!(
        locate(show, |_| Some(FILE.to_string())),
        Some(("src/demo/__init__.py".to_string(), 8, 8))
    );
}

#[test]
fn indented_methods_are_located() {
    let file = "class C:\n    def m(self):\n        return 1\n";
    let show = "--- a.py\n+++ a.py\n@@ -1,2 +1,2 @@\n def m(self):\n-    return 1\n+    return 2\n";
    assert_eq!(
        locate(show, |_| Some(file.to_string())),
        Some(("a.py".to_string(), 3, 3))
    );
}

#[test]
fn diff_not_found_in_the_file_is_not_located() {
    let show = "--- a.py\n+++ a.py\n@@ -1,2 +1,2 @@\n def gone():\n-    return 1\n+    return 2\n";
    assert_eq!(locate(show, |_| Some(FILE.to_string())), None);
}

/// mutmut が作る作業用のファイル。元の関数は `x_<名前>__mutmut_orig` という名前になる。
const MUTATED: &str = "def x_label__mutmut_orig(n):\n    if n > 0:\n        return \"positive\"\n    return \"other\"\n\ndef x_label__mutmut_1(n):\n    if n >= 0:\n        return \"positive\"\n    return \"other\"\n\ndef x_double__mutmut_orig(x):\n    return x * 2\n\ndef x_double__mutmut_1(x):\n    return x / 2\n";
const SPANS: &str = r#"{"version": 1, "spans": {"x_label__mutmut_orig": [1, 4], "x_label__mutmut_1": [6, 9], "x_double__mutmut_orig": [11, 12], "x_double__mutmut_1": [14, 15]}}"#;

fn lines(l: &[u32]) -> BTreeSet<u32> {
    l.iter().copied().collect()
}

#[test]
fn functions_that_do_not_contain_changed_lines_are_untouched() {
    assert_eq!(
        untouched_functions(SPANS, MUTATED, FILE, &lines(&[8])).unwrap(),
        BTreeSet::from(["x_label".to_string()])
    );
    assert_eq!(
        untouched_functions(SPANS, MUTATED, FILE, &lines(&[2])).unwrap(),
        BTreeSet::from(["x_double".to_string()])
    );
}

#[test]
fn a_changed_definition_line_touches_the_function() {
    assert_eq!(
        untouched_functions(SPANS, MUTATED, FILE, &lines(&[7])).unwrap(),
        BTreeSet::from(["x_label".to_string()])
    );
}

#[test]
fn methods_are_matched_against_the_class_body() {
    let file =
        "class C:\n    def m(self):\n        return 1\n\n    def n(self):\n        return 2\n";
    let mutated = "class C:\n    def xǁCǁm__mutmut_orig(self):\n        return 1\n\n    def xǁCǁn__mutmut_orig(self):\n        return 2\n";
    let spans =
        r#"{"version": 1, "spans": {"xǁCǁm__mutmut_orig": [2, 3], "xǁCǁn__mutmut_orig": [5, 6]}}"#;
    assert_eq!(
        untouched_functions(spans, mutated, file, &lines(&[6])).unwrap(),
        BTreeSet::from(["xǁCǁm".to_string()])
    );
}

#[test]
fn a_function_whose_body_appears_where_lines_changed_is_kept() {
    // 本体が同じ関数は、どちらの場所にあるか決められないので、変更した行と重なりうるものとして残す
    let file = "def a():\n    return 1\n\n\ndef b():\n    return 1\n";
    let mutated =
        "def x_a__mutmut_orig():\n    return 1\n\ndef x_b__mutmut_orig():\n    return 1\n";
    let spans =
        r#"{"version": 1, "spans": {"x_a__mutmut_orig": [1, 2], "x_b__mutmut_orig": [4, 5]}}"#;
    assert_eq!(
        untouched_functions(spans, mutated, file, &lines(&[6])).unwrap(),
        BTreeSet::new()
    );
}

#[test]
fn a_function_not_found_in_the_file_is_kept() {
    let mutated = "def x_gone__mutmut_orig():\n    return 3\n";
    let spans = r#"{"version": 1, "spans": {"x_gone__mutmut_orig": [1, 2]}}"#;
    assert_eq!(
        untouched_functions(spans, mutated, FILE, &lines(&[8])).unwrap(),
        BTreeSet::new()
    );
}

#[test]
fn malformed_spans_are_an_error() {
    assert!(untouched_functions("{}", MUTATED, FILE, &lines(&[8])).is_err());
}

#[test]
fn blank_lines_before_and_after_a_function_in_its_span_are_ignored() {
    let mutated = "\n\ndef x_label__mutmut_orig(n):\n    if n > 0:\n        return \"positive\"\n    return \"other\"\n\n\ndef x_double__mutmut_orig(x):\n    return x * 2\n\n";
    let spans = r#"{"version": 1, "spans": {"x_label__mutmut_orig": [1, 7], "x_double__mutmut_orig": [8, 11]}}"#;
    assert_eq!(
        untouched_functions(spans, mutated, FILE, &lines(&[8])).unwrap(),
        BTreeSet::from(["x_label".to_string()])
    );
}

fn files(f: &[&str]) -> Vec<String> {
    f.iter().map(|s| s.to_string()).collect()
}

fn mutmut_table(text: &str) -> toml::Table {
    let table: toml::Table = text.parse().unwrap();
    table["tool"]["mutmut"].as_table().unwrap().clone()
}

#[test]
fn only_mutate_is_added_to_an_existing_mutmut_table() {
    let pyproject = "[project]\nname = \"demo\"\n\n[tool.mutmut]\nsource_paths = [\"src/\"]\n";
    let out = only_mutate(Some(pyproject), None, &files(&["src/demo/a.py"]))
        .unwrap()
        .unwrap();
    let table = mutmut_table(&out);
    assert_eq!(
        table["only_mutate"].as_array().unwrap(),
        &[toml::Value::from("src/demo/a.py")]
    );
    assert_eq!(
        table["source_paths"].as_array().unwrap(),
        &[toml::Value::from("src/")]
    );
    let all: toml::Table = out.parse().unwrap();
    assert_eq!(all["project"]["name"].as_str(), Some("demo"));
}

#[test]
fn only_mutate_is_added_when_there_is_no_configuration() {
    let out = only_mutate(None, None, &files(&["src/a.py", "src/b.py"]))
        .unwrap()
        .unwrap();
    assert_eq!(
        mutmut_table(&out)["only_mutate"].as_array().unwrap(),
        &[toml::Value::from("src/a.py"), toml::Value::from("src/b.py")]
    );
    let out = only_mutate(
        Some("[project]\nname = \"demo\"\n"),
        None,
        &files(&["src/a.py"]),
    )
    .unwrap()
    .unwrap();
    assert!(mutmut_table(&out).contains_key("only_mutate"));
}

#[test]
fn the_projects_own_only_mutate_is_kept() {
    let pyproject = "[tool.mutmut]\nonly_mutate = [\"src/core/*\"]\n";
    assert_eq!(
        only_mutate(Some(pyproject), None, &files(&["src/a.py"])).unwrap(),
        None
    );
}

#[test]
fn configuration_in_setup_cfg_is_left_alone() {
    // pyproject.toml に [tool.mutmut] を足すと、setup.cfg の [mutmut] が読まれなくなるため
    let cfg = "[metadata]\nname = demo\n\n[mutmut]\npaths_to_mutate = src/\n";
    assert_eq!(
        only_mutate(
            Some("[project]\nname = \"demo\"\n"),
            Some(cfg),
            &files(&["src/a.py"])
        )
        .unwrap(),
        None
    );
    assert!(
        only_mutate(
            None,
            Some("[metadata]\nname = demo\n"),
            &files(&["src/a.py"])
        )
        .unwrap()
        .is_some()
    );
}

#[test]
fn malformed_pyproject_is_an_error() {
    assert!(only_mutate(Some("[tool.mutmut"), None, &files(&["src/a.py"])).is_err());
}
