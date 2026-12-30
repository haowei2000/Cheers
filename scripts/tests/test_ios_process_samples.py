import contextlib
import importlib.util
import io
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("ios_samples", Path(__file__).parents[2] / "tools/sample-ios-ui-processes.py")
samples = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(samples)


class IosProcessSampleTests(unittest.TestCase):
    def test_healthy_command_is_not_profiled_and_its_failure_is_preserved(self):
        with tempfile.TemporaryDirectory() as directory, \
                patch.dict(os.environ, {"RUNNER_TEMP": directory}), \
                patch.object(sys, "argv", ["sampler", sys.executable, "-c", "print('ordinary output'); raise SystemExit(23)"]), \
                patch.object(samples, "simulator_processes") as lookup:
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                self.assertEqual(samples.main(), 23)
            self.assertEqual(output.getvalue(), "ordinary output\n")
            lookup.assert_not_called()

    def test_warning_requests_a_stack_without_changing_test_exit_status(self):
        with tempfile.TemporaryDirectory() as directory, \
                patch.dict(os.environ, {"RUNNER_TEMP": directory}), \
                patch.object(sys, "argv", ["sampler", sys.executable, "-c", "print('Unable to monitor event loop'); raise SystemExit(65)"]), \
                patch.object(samples, "simulator_processes", return_value=[]) as lookup:
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(samples.main(), 65)
            lookup.assert_called_once()

    def test_hosted_idle_and_snapshot_timeout_messages_request_stacks(self):
        # Exact failure messages from run 52517441807 on iOS 18.6. The idle
        # warning precedes the final snapshot failure by nearly three minutes.
        transcript = (
            "App event loop idle notification not received, will attempt to continue.\n"
            "App animations complete notification not received, will attempt to continue.\n"
            "Failed to get matching snapshot: Timed out while evaluating UI query."
        )
        with tempfile.TemporaryDirectory() as directory, \
                patch.dict(os.environ, {"RUNNER_TEMP": directory}), \
                patch.object(sys, "argv", ["sampler", sys.executable, "-c", f"print({transcript!r}); raise SystemExit(65)"]), \
                patch.object(samples, "simulator_processes", return_value=[]) as lookup:
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                self.assertEqual(samples.main(), 65)
            self.assertEqual(output.getvalue(), transcript + "\n")
            self.assertEqual(lookup.call_count, 3)

    def test_repeated_warnings_sample_the_same_process_once(self):
        requests = queue.Queue()
        executable = "/CoreSimulator/Devices/device/Cheers.app/Cheers"
        requests.put(("123", executable))
        requests.put(("123", executable))
        requests.put(None)
        with tempfile.TemporaryDirectory() as directory, \
                patch.object(samples, "simulator_executable", return_value=executable), \
                patch.object(samples.subprocess, "run") as run:
            samples.collect_stacks(threading.Event(), requests, Path(directory))
            self.assertEqual(run.call_count, 1)

    def test_exited_process_is_not_sampled(self):
        requests = queue.Queue()
        requests.put(("123", "/CoreSimulator/Devices/device/Cheers.app/Cheers"))
        requests.put(None)
        with tempfile.TemporaryDirectory() as directory, \
                patch.object(samples, "simulator_executable", return_value=""), \
                patch.object(samples.subprocess, "run") as run:
            samples.collect_stacks(threading.Event(), requests, Path(directory))
            run.assert_not_called()
