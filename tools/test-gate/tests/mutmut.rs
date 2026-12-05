use test_gate::adapters::mutmut::{locate, might_be_in, parse_results, survived};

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
