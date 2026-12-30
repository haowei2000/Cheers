import contextlib
import copy
import importlib.util
import io
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location("ios_suite_state", Path(__file__).parents[2] / "tools/ios-suite-state.py")
state = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(state)


class SuiteStateTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.environment = mock.patch.dict(os.environ, {
            "GITHUB_RUN_ID": "123", "GITHUB_SHA": "a" * 40, "GITHUB_RUN_ATTEMPT": "1",
            "CHEERS_IOS_PRODUCTS_KEY": "ios-products-v1-exact", "GITHUB_OUTPUT": str(self.root / "output"),
            "GITHUB_STEP_SUMMARY": str(self.root / "summary"),
            "RUNNER_TEMP": str(self.root / "ios-suites/unit"),
        })
        self.environment.start()
        self.addCleanup(self.environment.stop)

    def summary(self, suite="unit", **updates):
        count = state.summary_check.MINIMUM_TESTS[suite]
        return dict(result="Passed", totalTestCount=count, passedTests=count,
                    failedTests=0, skippedTests=0) | updates

    def record(self, suite="unit"):
        path = self.root / "ios-suites" / suite / "ios-test-summaries" / "suite.json"
        state.write_json(path, self.summary(suite))
        state.record_success(self.root, suite)
        return json.loads((self.root / "ios-current-results" / f"{suite}.json").read_text())

    def report(self):
        records = {suite: self.record(suite) for suite in state.SUITES}
        return {"identity": state.identity(), "attempt": state.attempt(), "suites": records}

    def test_initial_attempt_runs_without_any_checkpoint(self):
        state.prepare(self.root, "unit")
        self.assertIn("reused=false", (self.root / "output").read_text())
        self.assertFalse((self.root / "ios-current-results/unit.json").exists())
        self.assertEqual((self.root / "ios-suites/unit/cheers-ios-debug").resolve(),
                         (self.root / "cheers-ios-debug").resolve())

    def test_same_run_retry_retains_only_successful_suites(self):
        report = self.report()
        report["suites"]["ipad"] = {"status": "failed", "step_outcome": "failure"}
        state.write_json(self.root / "ios-previous-results/attempt-1/report.json", report)
        os.environ["GITHUB_RUN_ATTEMPT"] = "2"
        for suite, reused in (("unit", True), ("iphone", True), ("ipad", False), ("gateway", True)):
            with self.subTest(suite=suite):
                os.environ["RUNNER_TEMP"] = str(self.root / "ios-suites" / suite)
                state.prepare(self.root, suite)
                previous = state.previous_success(self.root / "ios-previous-results", suite, state.identity(), 2)
                self.assertEqual(previous is not None, reused)
        retained = json.loads((self.root / "ios-current-results/unit.json").read_text())
        self.assertEqual(retained["attempt"], 2)
        self.assertEqual(retained["evidence_attempt"], 1)
        self.assertEqual(retained["reused_from_attempt"], 1)

    def test_other_run_revision_or_products_cannot_supply_a_pass(self):
        original = self.report()
        for field in ("run_id", "sha", "products_key"):
            with self.subTest(field=field):
                report = copy.deepcopy(original)
                report["identity"][field] = "different"
                state.write_json(self.root / "previous/attempt-1/report.json", report)
                with self.assertRaises(ValueError):
                    state.previous_success(self.root / "previous", "unit", state.identity(), 2)

    def test_uploaded_suite_checkpoint_survives_without_final_worker_report(self):
        record = self.record()
        path = self.root / "ios-suite-checkpoints/unit"
        recovered = state.previous_success(path, "unit", state.identity(), 2)
        self.assertEqual(recovered, record)
        self.assertIsNone(state.previous_success(path, "ipad", state.identity(), 2))

    def test_foreign_standalone_checkpoint_is_rejected(self):
        record = self.record()
        record["identity"]["sha"] = "b" * 40
        state.write_json(self.root / "previous/attempt-1/unit.json", record)
        with self.assertRaises(ValueError):
            state.previous_success(self.root / "previous", "unit", state.identity(), 2)

    def test_incomplete_or_skipped_counts_cannot_be_recorded(self):
        path = self.root / "ios-suites/unit/ios-test-summaries/suite.json"
        for updates in (dict(skippedTests=1), dict(passedTests=0), dict(failedTests=1),
                        dict(result="Failed"), dict(totalTestCount=70, passedTests=70)):
            with self.subTest(updates=updates):
                state.write_json(path, self.summary(**updates))
                with self.assertRaises(ValueError):
                    state.record_success(self.root, "unit")

    def test_claimed_pass_is_revalidated_when_resuming(self):
        report = self.report()
        report["suites"]["unit"]["summary"]["skippedTests"] = 1
        state.write_json(self.root / "previous/report.json", report)
        with self.assertRaises(ValueError):
            state.previous_success(self.root / "previous", "unit", state.identity(), 2)

    def test_future_or_current_attempt_cannot_be_used_as_previous(self):
        report = self.report()
        state.write_json(self.root / "previous/report.json", report)
        with self.assertRaises(ValueError):
            state.previous_success(self.root / "previous", "unit", state.identity(), 1)

    def test_one_failure_does_not_remove_other_suite_results(self):
        self.report()
        with mock.patch.dict(os.environ, dict(UNIT_OUTCOME="success", IPHONE_OUTCOME="failure",
                                              IPAD_OUTCOME="success", GATEWAY_OUTCOME="success")):
            report = state.collect(self.root)
        self.assertEqual(report["suites"]["iphone"]["status"], "failed")
        for suite in ("unit", "ipad", "gateway"):
            with self.subTest(suite=suite):
                state.require(report, [suite])
        with self.assertRaisesRegex(ValueError, "iphone: worker step outcome=failure"):
            state.require(report, state.SUITES)

    def test_failed_suite_reports_only_test_names(self):
        path = self.root / "ios-suites/iphone/ios-test-summaries/phone.json"
        state.write_json(path, {"testFailures": [
            {"testName": "RecoveryTests.testDraft()", "failureText": "private draft"},
            {"testName": "RecoveryTests.testDraft()"},
        ]})
        with mock.patch.dict(os.environ, {"IPHONE_OUTCOME": "failure"}):
            report = state.collect(self.root)
        self.assertEqual(report["suites"]["iphone"]["failed_tests"], ["testDraft"])
        with self.assertRaisesRegex(ValueError, "iphone: worker step outcome=failure .*testDraft"):
            state.require(report, ["iphone"])

    def test_identity_mismatch_is_distinct_from_worker_failure(self):
        report = self.report()
        report["suites"]["iphone"]["identity"] = {}
        with self.assertRaisesRegex(ValueError, "iphone: checkpoint identity mismatch"):
            state.require(report, ["iphone"])

    def test_successful_step_without_evidence_checkpoint_stays_failed(self):
        with mock.patch.dict(os.environ, {f"{suite.upper()}_OUTCOME": "success" for suite in state.SUITES}):
            report = state.collect(self.root)
        for suite in state.SUITES:
            self.assertEqual(report["suites"][suite]["status"], "failed")

    def test_failed_cancelled_or_skipped_step_cannot_use_an_existing_checkpoint(self):
        self.record()
        for outcome in ("failure", "cancelled", "skipped", ""):
            with self.subTest(outcome=outcome), mock.patch.dict(os.environ, {"UNIT_OUTCOME": outcome}):
                report = state.collect(self.root)
                with self.assertRaises(ValueError):
                    state.require(report, ["unit"])

    def test_independent_report_retry_accepts_original_worker_attempt(self):
        report = self.report()
        os.environ["GITHUB_RUN_ATTEMPT"] = "2"
        with contextlib.redirect_stdout(io.StringIO()) as output:
            state.require(report, ["unit"])
        self.assertIn("executed in attempt 1", output.getvalue())

    def test_invalid_evidence_provenance_fails(self):
        report = self.report()
        for value in (0, 2, None, "1"):
            with self.subTest(value=value):
                report["suites"]["unit"]["evidence_attempt"] = value
                with self.assertRaises(ValueError):
                    state.require(report, ["unit"])

    def test_preparation_refuses_a_shared_temporary_directory(self):
        os.environ["RUNNER_TEMP"] = str(self.root)
        with self.assertRaisesRegex(ValueError, "not isolated"):
            state.prepare(self.root, "unit")

    def test_evidence_shell_validates_only_the_current_suite_directory(self):
        repo = Path(__file__).parents[2]
        action = (repo / ".github/actions/ios-evidence/action.yml").read_text()
        block = re.search(r"      run: \|\n(.*?)(?=^    - |\Z)", action, re.M | re.S)[1]
        script = "\n".join(line[8:] for line in block.splitlines())
        binaries = self.root / "bin"
        binaries.mkdir()
        xcrun = binaries / "xcrun"
        xcrun.write_text('#!/bin/sh\ncat "$FIXTURE_SUMMARY"\n')
        xcrun.chmod(0o755)
        fixture = self.root / "fixture.json"
        for suite, count, succeeds in (("unit", 75, False), ("iphone", 11, True)):
            with self.subTest(suite=suite):
                root = self.root / "isolated" / suite
                (root / f"cheers-ios-{suite}.xcresult").mkdir(parents=True)
                state.write_json(fixture, self.summary(suite, totalTestCount=count, passedTests=count))
                result = subprocess.run(["bash", "-e", "-c", script], cwd=repo,
                                        env=dict(os.environ, EVIDENCE_ROOT=str(root), SUITE=suite,
                                                 PATH=str(binaries) + os.pathsep + os.environ["PATH"],
                                                 FIXTURE_SUMMARY=str(fixture)), capture_output=True, text=True)
                self.assertEqual(result.returncode == 0, succeeds, result.stdout + result.stderr)
                self.assertEqual(len(list((root / "ios-test-summaries").glob("*.json"))), 1)


if __name__ == "__main__":
    unittest.main()
