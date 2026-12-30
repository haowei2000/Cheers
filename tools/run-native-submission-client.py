#!/usr/bin/env python3
"""Run native UI acceptance with only the owning fixture's temporary identity.

The config contains synthetic credentials for an isolated loopback Gateway.
Never print it, use a shared account, or point this runner at production.
"""
import json
import os
from pathlib import Path
import plistlib
import subprocess
import sys
import tempfile
from contextlib import ExitStack
import importlib.util

ROOT = Path(__file__).resolve().parents[1]


def main():
    platform, source = sys.argv[1:]
    config = json.loads(Path(source).read_text())
    if platform == "android":
        args = ["gradle", "--no-daemon", "-p", str(ROOT / "apps/android"), ":app:connectedDebugAndroidTest"]
        args += [f"-Pandroid.testInstrumentationRunnerArguments.cheers.{key}={value}" for key, value in config.items()]
        # Forward normal build/test output without echoing credential-bearing argv.
        result = subprocess.run(args, check=False)
        return result.returncode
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
