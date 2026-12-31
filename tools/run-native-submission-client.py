#!/usr/bin/env python3
"""Run native UI acceptance with only the owning fixture's temporary identity.

The config contains synthetic credentials for an isolated loopback Gateway.
Never print it, use a shared account, or point this runner at production.
"""
import json
import os
from pathlib import Path
import plistlib
import re
import shlex
import subprocess
import sys
import tempfile
import time
import uuid
from contextlib import ExitStack
import importlib.util
from urllib.parse import urlparse

ROOT = Path(__file__).resolve().parents[1]


def main():
    platform, source = sys.argv[1:]
    config = json.loads(Path(source).read_text())
    if platform == "android":
        usb = os.environ.get("CHEERS_ANDROID_USB_TEST")
        if usb:
            if usb not in ("suite", "restart"):
                raise ValueError("Expected suite or restart for the USB test")
            return run_android_usb(config, usb)
        args = ["gradle", "--no-daemon", "-p", str(ROOT / "apps/android"), ":app:connectedDebugAndroidTest"]
        # A USB device cannot reach the emulator-only host alias. Never replace
        # an existing reverse rule or expose the ephemeral Gateway on the LAN.
        reverse = os.environ.get("CHEERS_ANDROID_USB") == "1"
        if reverse:
            endpoint = urlparse(config["gateway"])
            if endpoint.hostname != "10.0.2.2" or not endpoint.port:
                raise ValueError("expected an emulator loopback fixture")
            port = f"tcp:{endpoint.port}"
            config["gateway"] = f"http://127.0.0.1:{endpoint.port}"
            subprocess.run(["adb", "reverse", "--no-rebind", port, port], check=True)
        args += [f"-Pandroid.testInstrumentationRunnerArguments.cheers.{key}={value}" for key, value in config.items()]
        # Forward normal build/test output without echoing credential-bearing argv.
        try:
            return subprocess.run(args, check=False).returncode
        finally:
            if reverse:
                subprocess.run(["adb", "reverse", "--remove", port], check=True)
    if platform != "ios":
        raise ValueError("native platform must be android or ios")
    with ExitStack() as cleanup:
        bind = os.environ.get("CHEERS_NATIVE_TLS_BIND")
        if bind:
            spec = importlib.util.spec_from_file_location("native_tls", Path(__file__).with_name("native-test-tls.py"))
            module = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(module)
            config.update(cleanup.enter_context(module.bridge(config["gateway"], bind)))
        return run_ios(config)


def run_android_usb(config, mode):
    """Stop only a debug app that reached this run's unique pending-send checkpoint."""
    adb = ["adb", "-d"]
    package = "com.cheers.android.debug"
    channel = str(uuid.UUID(config["channel"]))
    endpoint = re.fullmatch(r"http://10\.0\.2\.2:([0-9]+)", config["gateway"])
    if not endpoint:
        raise ValueError("Expected the emulator fixture endpoint")
    port = int(subprocess.check_output(
        adb + ["reverse", "--no-rebind", "tcp:0", f"tcp:{int(endpoint[1])}"], text=True
    ))
    try:
        config = dict(config, gateway=f"http://127.0.0.1:{port}")

        def start(phase):
            selection = "com.cheers.android.SubmissionRecoveryUiTest"
            if phase != "suite":
                selection += "#realGatewayRecoversOneCommittedSendAndAgentResult"
            command = ["am", "instrument", "-w", "-e", "class", selection]
            for key, value in dict(config, processPhase=phase).items():
                command.extend(["-e", "cheers." + key, str(value)])
            command.append(package + ".test/androidx.test.runner.AndroidJUnitRunner")
            child = subprocess.Popen(adb + ["shell", "-T"], stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
            child.stdin.write(shlex.join(command) + "\n")
            child.stdin.close()
            child.stdin = None
            return child

        if mode == "restart":
            checkpoint = f"files/recovery-{channel}.json"
            with start("stop") as first:
                deadline = time.monotonic() + 60
                while first.poll() is None and time.monotonic() < deadline:
                    probe = subprocess.run(adb + ["shell", "run-as", package, "cat", checkpoint],
                                           capture_output=True, text=True, timeout=5)
                    if probe.returncode == 0 and probe.stdout.strip().endswith("}"):
                        pid = json.loads(probe.stdout)["pid"]
                        if subprocess.check_output(adb + ["shell", "pidof", package], text=True).strip() != str(pid):
                            raise RuntimeError("Checkpoint does not belong to the running test")
                        subprocess.run(adb + ["shell", "am", "force-stop", package], check=True, timeout=10)
                        first.wait(timeout=15)
                        print("Stopped Android process with an unconfirmed submission", flush=True)
                        break
                    time.sleep(0.25)
                else:
                    raise RuntimeError("Android did not reach the pending-send checkpoint")
        with start("restore" if mode == "restart" else "suite") as runner:
            try:
                output, _ = runner.communicate(timeout=180)
            except subprocess.TimeoutExpired:
                runner.kill()
                raise
            match = re.search(r"^OK \((\d+) tests?\)$", output, re.MULTILINE)
            if runner.returncode or not match or int(match[1]) < (1 if mode == "restart" else 22):
                for line in output.splitlines():
                    if "SubmissionRecoveryUiTest.kt:" in line or "Error in " in line:
                        print(line[:200])
                raise RuntimeError("Android USB acceptance failed")
            print(f"Android USB {mode} passed {match[1]} tests")
        return 0
    finally:
        subprocess.run(adb + ["reverse", "--remove", f"tcp:{port}"], check=True)


def run_ios(config):
    products = Path(os.environ["RUNNER_TEMP"]) / "cheers-ios-debug/Build/Products"
    original = next(products.glob("*.xctestrun"))
    plan = plistlib.loads(original.read_bytes())
    targets = [target for configuration in plan.get("TestConfigurations", []) for target in configuration["TestTargets"]]
    if not targets:  # Older Xcode format, with target names at the root.
        targets = [value for value in plan.values() if isinstance(value, dict) and "TestBundlePath" in value]
    updated = False
    for target in targets:
        if "CheersUITests" not in target.get("TestBundlePath", ""):
            continue
        values = {"CHEERS_NATIVE_" + key.upper(): str(value) for key, value in config.items()}
        target.setdefault("EnvironmentVariables", {}).update(values)
        target.setdefault("UITargetAppEnvironmentVariables", {}).update(values)
        updated = True
    if not updated:
        raise ValueError("built CheersUITests target missing from xctestrun")
    # Keep __TESTROOT__ relative paths pointing to the existing built products.
    handle, name = tempfile.mkstemp(prefix="native-submissions-", suffix=".xctestrun", dir=products)
    os.close(handle)
    selected = Path(name)
    try:
        selected.write_bytes(plistlib.dumps(plan))
        return subprocess.run([
            "xcodebuild", "-xctestrun", str(selected), "-destination", "id=" + os.environ["CHEERS_IPHONE_ID"],
            "-resultBundlePath", str(Path(os.environ["RUNNER_TEMP"]) / "cheers-ios-native.xcresult"),
            "-parallel-testing-enabled", "NO", "-test-timeouts-enabled", "YES",
            "-maximum-test-execution-time-allowance", "300",
            "-only-testing:CheersUITests/SubmissionGatewayUITests", "test-without-building",
        ], check=False).returncode
    finally:
        selected.unlink(missing_ok=True)


if __name__ == "__main__":
    sys.exit(main())
