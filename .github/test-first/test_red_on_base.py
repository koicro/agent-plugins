import unittest

from red_on_base import (
    BUILD_FAILED,
    integration_test_name,
    judge,
    new_tests,
    parse_listing,
    parse_results,
)

LISTING = """\
   Compiling pii-guard v0.1.0 (/w/pii-guard)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 1.00s
     Running unittests src/lib.rs (target/debug/deps/pii_guard-be6d)
0 tests, 0 benchmarks
     Running tests/detect.rs (target/debug/deps/detect-2380)
iban: test
phone_numbers: test

2 tests, 0 benchmarks
     Running tests/sql.rs (target/debug/deps/sql-11aa)
select_star_is_blocked: test

1 test, 0 benchmarks
"""

RESULTS = """\
running 4 tests
test iban ... ok
test phone_numbers ... FAILED
test slow_one ... ignored
test reasoned ... ignored, needs a database

failures:
---- phone_numbers stdout ----
test text that looks like a result ... ok
"""


class ParseListingTest(unittest.TestCase):
    def test_groups_test_names_by_target(self):
        self.assertEqual(
            parse_listing(LISTING),
            {
                "unittests src/lib.rs": set(),
                "tests/detect.rs": {"iban", "phone_numbers"},
                "tests/sql.rs": {"select_star_is_blocked"},
            },
        )

    def test_empty_output_has_no_targets(self):
        self.assertEqual(parse_listing(""), {})

    def test_benchmarks_are_not_tests(self):
        out = "     Running tests/a.rs (x)\nfast: bench\nreal: test\n"
        self.assertEqual(parse_listing(out), {"tests/a.rs": {"real"}})


class IntegrationTestNameTest(unittest.TestCase):
    def test_single_file_target(self):
        self.assertEqual(integration_test_name("tests/sql.rs"), "sql")

    def test_directory_target(self):
        self.assertEqual(integration_test_name("tests/cli/main.rs"), "cli")

    def test_unit_tests_inside_src_are_not_integration_tests(self):
        self.assertIsNone(integration_test_name("unittests src/lib.rs"))
        self.assertIsNone(integration_test_name("unittests src/main.rs"))


class ParseResultsTest(unittest.TestCase):
    def test_reads_status_of_each_test(self):
        self.assertEqual(
            parse_results(RESULTS),
            {
                "iban": "ok",
                "phone_numbers": "FAILED",
                "slow_one": "ignored",
                "reasoned": "ignored",
            },
        )

    def test_output_without_results_is_empty(self):
        self.assertEqual(parse_results("error[E0425]: cannot find function"), {})


class NewTestsTest(unittest.TestCase):
    def test_tests_only_in_head_are_new(self):
        head = {"tests/a.rs": {"x", "y"}, "tests/b.rs": {"z"}, "tests/c.rs": {"w"}}
        base = {"tests/a.rs": {"x"}, "tests/b.rs": {"z"}}
        self.assertEqual(new_tests(head, base), {"tests/a.rs": {"y"}, "tests/c.rs": {"w"}})

    def test_removed_tests_are_not_new(self):
        self.assertEqual(new_tests({"tests/a.rs": set()}, {"tests/a.rs": {"x"}}), {})


class JudgeTest(unittest.TestCase):
    def test_new_tests_failing_on_base_pass(self):
        new = {"tests/a.rs": {"x", "y"}}
        outcomes = {"tests/a.rs": {"x": "FAILED", "y": "FAILED", "old": "ok"}}
        self.assertEqual(judge(True, new, outcomes), [])

    def test_build_failure_on_base_counts_as_failing(self):
        new = {"tests/a.rs": {"x"}}
        self.assertEqual(judge(True, new, {"tests/a.rs": BUILD_FAILED}), [])

    def test_changed_implementation_without_new_tests_is_a_violation(self):
        violations = judge(True, {}, {})
        self.assertEqual(len(violations), 1)
        self.assertIn("新しいテストがない", violations[0])

    def test_new_test_passing_on_base_is_a_violation(self):
        violations = judge(True, {"tests/a.rs": {"x", "y"}}, {"tests/a.rs": {"x": "FAILED", "y": "ok"}})
        self.assertEqual(len(violations), 1)
        self.assertIn("tests/a.rs y", violations[0])
        self.assertIn("成功した", violations[0])

    def test_ignored_new_test_is_a_violation(self):
        violations = judge(True, {"tests/a.rs": {"x"}}, {"tests/a.rs": {"x": "ignored"}})
        self.assertEqual(len(violations), 1)
        self.assertIn("無視", violations[0])

    def test_new_test_that_did_not_run_is_a_violation(self):
        violations = judge(True, {"tests/a.rs": {"x"}}, {"tests/a.rs": {}})
        self.assertEqual(len(violations), 1)
        self.assertIn("実行されなかった", violations[0])

    def test_new_unit_test_inside_src_is_a_violation(self):
        violations = judge(True, {"unittests src/lib.rs": {"m::t"}}, {})
        self.assertEqual(len(violations), 1)
        self.assertIn("tests/", violations[0])

    def test_each_violation_is_reported(self):
        new = {"tests/a.rs": {"x", "y"}}
        outcomes = {"tests/a.rs": {"x": "ok", "y": "ok"}}
        self.assertEqual(len(judge(True, new, outcomes)), 2)

    def test_unchanged_implementation_has_no_requirement(self):
        self.assertEqual(judge(False, {}, {}), [])


if __name__ == "__main__":
    unittest.main()
