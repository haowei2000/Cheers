import importlib.util
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


SPEC = importlib.util.spec_from_file_location("ios_simulator", Path(__file__).parents[2] / "tools/ios-test-simulator.py")
simulator = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(simulator)

LEGACY = "com.apple.CoreSimulator.SimRuntime.iOS-18-6"
CURRENT = "com.apple.CoreSimulator.SimRuntime.iOS-26-2"
CREATED = "ABCDEFAB-2222-4333-8444-555555555555"


def inventory():
    # The failing hosted image enumerated legacy devices before current SDK devices.
    return {
        "runtimes": [
            {"identifier": LEGACY, "version": "18.6", "buildversion": "22G86", "isAvailable": True},
            {"identifier": CURRENT, "version": "26.2", "buildversion": "23C54", "isAvailable": True},
        ],
        "devicetypes": [{"identifier": value} for value in simulator.DEVICE_TYPES.values()],
        "devices": {LEGACY: [{"udid": "legacy-preinstalled-device"}], CURRENT: []},
    }


class IosSimulatorTests(unittest.TestCase):
    def test_selects_sdk_runtime_instead_of_first_legacy_runtime(self):
        for runtimes in (inventory()["runtimes"], list(reversed(inventory()["runtimes"]))):
            with self.subTest(order=[item["version"] for item in runtimes]):
                self.assertEqual(simulator.select_runtime({"runtimes": runtimes}, "26.2.0")["identifier"], CURRENT)

    def test_missing_or_unavailable_sdk_runtime_never_falls_back(self):
        for runtimes in (inventory()["runtimes"][:1],
                         [dict(item, isAvailable=False) for item in inventory()["runtimes"]]):
            with self.subTest(runtimes=runtimes), self.assertRaisesRegex(RuntimeError, "iOS 26.2"):
                simulator.select_runtime({"runtimes": runtimes}, "26.2")

    def test_rejects_workstation_and_self_hosted_provisioning(self):
        for environment in ({}, {"GITHUB_ACTIONS": "true", "RUNNER_ENVIRONMENT": "self-hosted"}):
            with self.subTest(environment=environment), patch.dict(os.environ, environment, clear=True), \
                    patch.object(simulator.platform, "system", return_value="Darwin"):
                with self.assertRaisesRegex(RuntimeError, "restricted"):
                    simulator.runner_root()

    def create(self, root, family="iPhone"):
        output = root / "github-output"
        with patch.dict(os.environ, {"GITHUB_RUN_ID": "123", "GITHUB_RUN_ATTEMPT": "1", "GITHUB_OUTPUT": str(output)}), \
                patch.object(simulator, "read_command", side_effect=["26.2", json.dumps(inventory()), CREATED.lower()]) as read:
            simulator.create(root, family, "unit")
        return output, read

    def test_creates_new_device_and_records_runtime_and_owner(self):
        for family in simulator.DEVICE_TYPES:
            with self.subTest(family=family), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                output, read = self.create(root, family)
                self.assertEqual(output.read_text(), f"id={CREATED}\n")
                self.assertEqual(read.call_args.args, ("xcrun", "simctl", "create", "cheers-ci-123-1-unit", simulator.DEVICE_TYPES[family], CURRENT))
                state = json.loads((root / simulator.STATE_FILE).read_text())
                self.assertEqual((state["id"], state["sdk"], state["runtime"], state["run_id"]), (CREATED, "26.2", CURRENT, "123"))

    def test_existing_owner_record_prevents_second_creation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.create(root)
            with patch.object(simulator, "read_command") as read, self.assertRaisesRegex(RuntimeError, "already owns"):
                simulator.create(root, "iPhone", "unit")
            read.assert_not_called()

    def test_cleanup_deletes_only_owned_device_and_retains_evidence(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.create(root)
            devices = {"devices": {CURRENT: [
                {"udid": CREATED.lower(), "name": "cheers-ci-123-1-unit", "state": "Booted"},
                {"udid": "another-device", "name": "iPhone 16 Pro", "state": "Booted"},
            ]}}
            with patch.dict(os.environ, {"GITHUB_RUN_ID": "123", "GITHUB_RUN_ATTEMPT": "1"}), \
                    patch.object(simulator, "read_command", return_value=json.dumps(devices)), \
                    patch.object(simulator.subprocess, "run") as run:
                simulator.cleanup(root)
            self.assertEqual([call.args[0] for call in run.call_args_list], [
                ["xcrun", "simctl", "shutdown", CREATED], ["xcrun", "simctl", "delete", CREATED],
            ])
            self.assertTrue(all(call.kwargs["check"] and call.kwargs["timeout"] <= 45 for call in run.call_args_list))
            self.assertEqual(json.loads((root / simulator.STATE_FILE).read_text())["cleanup"], "deleted")

    def test_cleanup_refuses_changed_owner_or_device_identity(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.create(root)
            for attempt, name in (("2", "cheers-ci-123-1-unit"), ("1", "someone-elses-device")):
                devices = {"devices": {CURRENT: [{"udid": CREATED, "name": name, "state": "Booted"}]}}
                with self.subTest(attempt=attempt, name=name), \
                        patch.dict(os.environ, {"GITHUB_RUN_ID": "123", "GITHUB_RUN_ATTEMPT": attempt}), \
                        patch.object(simulator, "read_command", return_value=json.dumps(devices)), \
                        patch.object(simulator.subprocess, "run") as run:
                    with self.assertRaisesRegex(RuntimeError, "ownership|identity"):
                        simulator.cleanup(root)
                    run.assert_not_called()

    def test_cleanup_without_creation_has_no_effect(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(simulator, "read_command") as read:
            simulator.cleanup(Path(directory))
            read.assert_not_called()
