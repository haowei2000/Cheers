import importlib.util
from pathlib import Path
import unittest

SPEC = importlib.util.spec_from_file_location("ios_summary", Path(__file__).parents[2] / "tools/check-ios-test-summary.py")
summary = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(summary)


class IosSummaryTests(unittest.TestCase):
    def report(self, count=76, **updates):
        return dict(result="Passed", totalTestCount=count, passedTests=count,
                    failedTests=0, skippedTests=0) | updates

    def test_baselines_and_added_tests_pass(self):
        for suite, minimum in summary.MINIMUM_TESTS.items():
            for count in (minimum, minimum + 1):
                self.assertEqual(summary.verify(suite, [self.report(count)]), count)

    def test_missing_empty_reduced_failed_skipped_or_incomplete_runs_fail(self):
        cases = [[], [self.report(0)], [self.report(70)], [self.report(result="Failed")],
                 [self.report(failedTests=1)], [self.report(skippedTests=1)],
                 [self.report(passedTests=70)], [self.report(totalTestCount=None)],
                 [self.report(1), self.report(70)]]
        for reports in cases:
            with self.subTest(reports=reports):
                with self.assertRaises(ValueError):
                    summary.verify("unit", reports)

    def test_nested_destination_counts_do_not_replace_run_total(self):
        report = self.report(0, devicesAndConfigurations=[self.report(76)])
        with self.assertRaises(ValueError):
            summary.verify("unit", [report])

    def test_original_counts_cannot_drop_the_added_recovery_cases(self):
        for suite, count in (("unit", 71), ("unit", 74), ("unit", 75), ("iphone", 6), ("ipad", 6), ("iphone", 10), ("ipad", 10), ("gateway", 1)):
            with self.subTest(suite=suite), self.assertRaises(ValueError):
                summary.verify(suite, [self.report(count)])
