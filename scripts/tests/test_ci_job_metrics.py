import importlib.util
from pathlib import Path
import unittest

SPEC = importlib.util.spec_from_file_location("ci_job_metrics", Path(__file__).parents[1] / "ci_job_metrics.py")
metrics = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(metrics)


class JobMetricsTests(unittest.TestCase):
    def job(self, attempt=1):
        return {
            "name": "iOS iPhone UI Acceptance", "html_url": "https://example.test/job",
            "run_attempt": attempt, "conclusion": "failure",
            "created_at": "2026-12-29T00:00:00Z",
            "started_at": "2026-12-29T00:01:00Z", "completed_at": "2026-12-29T00:03:00Z",
            "steps": [
                {"name": name, "conclusion": conclusion, "started_at": "2026-12-29T00:01:00Z",
                 "completed_at": "2026-12-29T00:01:30Z"}
                for name, conclusion in [
                    ("Download compiled test products", "success"),
                    ("Boot simulator before starting test timeouts", "success"),
                    ("Run compiled unit or UI suite", "failure"),
                    ("Native iOS recovery against the real Gateway and local Agent", "skipped"),
                ]
            ],
        }

    def test_pagination_attempts_and_failed_test_time_are_retained(self):
        reports = metrics.analyze([{"jobs": [self.job()]}, {"jobs": [self.job(2)]}])
        self.assertEqual([r["attempt"] for r in reports], [1, 2])
        self.assertEqual(reports[0]["queue_seconds"], 60)
        self.assertEqual(reports[0]["execution_seconds"], 120)
        self.assertEqual(reports[0]["stage_seconds"], {"artifacts": 30, "simulator_boot": 30, "tests": 30})
        self.assertEqual(reports[0]["conclusion"], "failure")
        self.assertEqual(reports[1]["reused_from_attempt"], 1)
        self.assertIsNone(reports[1]["execution_seconds"])
        self.assertIsNone(reports[1]["queue_seconds"])
        self.assertEqual(reports[1]["stage_seconds"], {})

    def test_inherited_result_detection_does_not_depend_on_page_order(self):
        reports = metrics.analyze([{"jobs": [self.job(2)]}, {"jobs": [self.job()]}])
        self.assertEqual(reports[0]["reused_from_attempt"], 1)
        self.assertIsNone(reports[1]["reused_from_attempt"])

    def test_new_execution_in_a_later_attempt_is_measured(self):
        retry = self.job(2)
        retry.update(started_at="2026-12-29T00:04:00Z", completed_at="2026-12-29T00:06:00Z")
        reports = metrics.analyze({"jobs": [self.job(), retry]})
        self.assertIsNone(reports[1]["reused_from_attempt"])
        self.assertEqual(reports[1]["execution_seconds"], 120)

    def test_skipped_and_reversed_timestamps_are_not_execution_time(self):
        job = self.job(2)
        job.update(conclusion="skipped", started_at="2026-12-29T00:04:00Z")
        report = metrics.analyze({"jobs": [job]})[0]
        self.assertIsNone(report["execution_seconds"])
        self.assertIsNone(report["queue_seconds"])
        self.assertEqual(report["stage_seconds"], {})
        self.assertIsNone(metrics.seconds(job["started_at"], job["completed_at"]))

    def test_missing_timestamps_are_unknown_and_non_ios_is_excluded(self):
        job = self.job()
        del job["created_at"]
        job["completed_at"] = None
        other = dict(job, name="Frontend Build")
        reports = metrics.analyze({"jobs": [job, other]})
        self.assertEqual(len(reports), 1)
        self.assertIsNone(reports[0]["queue_seconds"])
        self.assertIsNone(reports[0]["execution_seconds"])

    def test_baseline_and_new_stage_names(self):
        for name, expected in {
            "Build for testing (iOS Simulator, unsigned)": "compilation",
            "Compile native Gateway acceptance": "compilation",
            "Test (unit and accessibility UI)": "tests",
            "Test iPad accessibility UI": "tests",
            "Check durable submission recovery": "portable_checks",
            "Upload compiled test products": "artifacts",
            "Restore compatible compiled products": "artifacts",
            "Save verified compiled products": "artifacts",
            "Verify packaged inputs and name this run's artifact": "artifacts",
            "Run unit suite": "suite_total",
            "Run iPhone UI suite": "suite_total",
            "Run iPad UI suite": "suite_total",
            "Run real Gateway suite": "suite_total",
        }.items():
            self.assertEqual(metrics.stage(name), expected)

    def test_queued_job_does_not_report_placeholder_as_zero_queue_time(self):
        job = self.job()
        job.update(status="queued", conclusion=None, completed_at=None, steps=[])
        job["started_at"] = job["created_at"]
        report = metrics.analyze({"jobs": [job]})[0]
        self.assertEqual(report["status"], "queued")
        self.assertIsNone(report["conclusion"])
        self.assertIsNone(report["queue_seconds"])
        self.assertIsNone(report["execution_seconds"])

    def test_capacity_cancellation_without_a_runner_is_only_queue_time(self):
        job = self.job()
        job.update(status="completed", conclusion="cancelled", runner_id=0,
                   runner_name="", steps=[], completed_at="2026-12-29T00:15:00Z")
        job["started_at"] = job["created_at"]
        report = metrics.analyze({"jobs": [job]})[0]
        self.assertEqual(report["queue_seconds"], 900)
        self.assertIsNone(report["execution_seconds"])
        self.assertEqual(report["stage_seconds"], {})
        self.assertTrue(report["never_started"])
        self.assertEqual(report["conclusion"], "cancelled")

    def test_cancellation_after_runner_allocation_keeps_execution_time(self):
        job = self.job()
        job.update(status="completed", conclusion="cancelled", runner_id=123,
                   runner_name="GitHub Actions worker")
        report = metrics.analyze({"jobs": [job]})[0]
        self.assertEqual(report["execution_seconds"], 120)
        self.assertFalse(report.get("never_started", False))
