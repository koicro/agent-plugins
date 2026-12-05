use std::collections::{BTreeMap, BTreeSet};

use test_gate::diff::{changed_files, changed_lines};

const DIFF: &str = "\
diff --git a/src/lib.rs b/src/lib.rs
index 1111111..2222222 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -3 +3 @@ pub fn label(n: i32) -> &'static str {
-    old
+    new
@@ -10,0 +11,3 @@ pub fn label(n: i32) -> &'static str {
+pub fn double(x: i32) -> i32 {
+    x * 2
+}
@@ -20,2 +23,0 @@ fn removed() {
-    gone
-    gone
diff --git a/src/new.rs b/src/new.rs
new file mode 100644
--- /dev/null
+++ b/src/new.rs
@@ -0,0 +1,2 @@
+pub fn a() {}
+pub fn b() {}
diff --git a/src/old.rs b/src/old.rs
deleted file mode 100644
--- a/src/old.rs
+++ /dev/null
@@ -1 +0,0 @@
-pub fn c() {}
";

fn lines(items: &[(&str, &[u32])]) -> BTreeMap<String, BTreeSet<u32>> {
    items
        .iter()
        .map(|(f, ls)| (f.to_string(), ls.iter().copied().collect()))
        .collect()
}

#[test]
fn reads_added_and_modified_lines_of_each_file() {
    assert_eq!(
        changed_lines(DIFF),
        lines(&[("src/lib.rs", &[3, 11, 12, 13]), ("src/new.rs", &[1, 2])])
    );
}

#[test]
fn empty_diff_has_no_changed_lines() {
    assert!(changed_lines("").is_empty());
}

#[test]
fn changed_files_include_deleted_files() {
    let files: Vec<String> = changed_files(DIFF).into_iter().collect();
    assert_eq!(files, ["src/lib.rs", "src/new.rs", "src/old.rs"]);
}
