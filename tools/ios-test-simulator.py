#!/usr/bin/env python3
"""Create an owned CI simulator on the selected Xcode's exact SDK runtime."""
import argparse
import json
import os
from pathlib import Path
import platform
import subprocess
import time
import uuid


DEVICE_TYPES = {
    "iPhone": "com.apple.CoreSimulator.SimDeviceType.iPhone-16-Pro",
    "iPad": "com.apple.CoreSimulator.SimDeviceType.iPad-Pro-11-inch-M4-8GB",
}
STATE_FILE = "cheers-ios-simulator.json"


def runner_root():
    if (os.environ.get("GITHUB_ACTIONS") != "true"
            or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted"
            or platform.system() != "Darwin"):
        raise RuntimeError("Simulator provisioning is restricted to hosted GitHub macOS CI")
    return Path(os.environ["RUNNER_TEMP"]).resolve()


def version(value):
    parts = value.split(".")
    if not 1 <= len(parts) <= 3 or not all(part.isdecimal() for part in parts):
        raise ValueError(f"Invalid simulator version: {value!r}")
    return tuple(map(int, parts)) + (0,) * (3 - len(parts))


def select_runtime(inventory, sdk):
    matches = [runtime for runtime in inventory["runtimes"]
               if runtime["identifier"].startswith("com.apple.CoreSimulator.SimRuntime.iOS-")
               and runtime.get("isAvailable", False)
               and version(runtime["version"]) == version(sdk)]
    if len(matches) != 1:
        raise RuntimeError(f"Require exactly one available iOS {sdk} runtime; found {len(matches)}")
    return matches[0]


def read_command(*command, timeout=30):
    return subprocess.check_output(command, text=True, timeout=timeout).strip()


def discover_inventory(root):
    # The first simctl query activates CoreSimulatorService and checks mounted
    # runtimes. Successful hosted selections already took 63s before this tool.
    log = root / "cheers-ios-simulator-bootstrap.log"
    log.write_text("Initializing CoreSimulator inventory (bounded at 180 seconds)\n")
    print("Initializing CoreSimulator inventory (bounded at 180 seconds)", flush=True)
    began = time.monotonic()
    try:
        raw = read_command("xcrun", "simctl", "list", "-j", timeout=180)
        (root / "cheers-ios-simulator-inventory.json").write_text(raw + "\n")
        return json.loads(raw)
    except Exception as error:
        with log.open("a") as output:
            output.write(f"{type(error).__name__}: {error}\n")
            partial = getattr(error, "output", None)
            if partial:
                output.write(partial.decode(errors="replace") if isinstance(partial, bytes) else partial)
        raise
    finally:
        elapsed = time.monotonic() - began
        with log.open("a") as output:
            output.write(f"Inventory initialization elapsed: {elapsed:.1f}s\n")
        print(f"CoreSimulator inventory initialization elapsed: {elapsed:.1f}s", flush=True)


def create(root, family, suite):
    state_file = root / STATE_FILE
    if state_file.exists():
        raise RuntimeError("This job already owns a simulator; refusing to overwrite its record")
    sdk = read_command("xcrun", "--sdk", "iphonesimulator", "--show-sdk-version")
    inventory = discover_inventory(root)
    runtime = select_runtime(inventory, sdk)
    device_type = DEVICE_TYPES[family]
    if not any(item["identifier"] == device_type for item in inventory["devicetypes"]):
        raise RuntimeError(f"Required device type is unavailable: {device_type}")
    run_id = os.environ["GITHUB_RUN_ID"]
    attempt = os.environ["GITHUB_RUN_ATTEMPT"]
    if not run_id.isdecimal() or not attempt.isdecimal():
        raise ValueError("Invalid GitHub run identity")
    name = f"cheers-ci-{run_id}-{attempt}-{suite}"
    device_id = str(uuid.UUID(read_command(
        "xcrun", "simctl", "create", name, device_type, runtime["identifier"]))).upper()
    state = {
        "id": device_id, "name": name, "run_id": run_id, "attempt": attempt,
        "sdk": sdk, "runtime": runtime["identifier"],
        "runtime_version": runtime["version"], "runtime_build": runtime["buildversion"],
        "device_type": device_type,
        "architecture": platform.machine(),
    }
    state_file.write_text(json.dumps(state, indent=2) + "\n")
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
        output.write(f"id={device_id}\n")
    print(f"Created {name}: {device_id}, iOS {runtime['version']} ({runtime['buildversion']}), SDK {sdk}")


def cleanup(root):
    state_file = root / STATE_FILE
    if not state_file.exists():
        return
    state = json.loads(state_file.read_text())
    if (state["run_id"] != os.environ["GITHUB_RUN_ID"]
            or state["attempt"] != os.environ["GITHUB_RUN_ATTEMPT"]):
        raise RuntimeError("Simulator ownership does not match this run")
    devices = json.loads(read_command("xcrun", "simctl", "list", "devices", "-j"))["devices"]
    matches = [device for device in devices.get(state["runtime"], [])
               if device["udid"].upper() == state["id"].upper()]
    if matches:
        device, = matches
        if device["name"] != state["name"] or not state["name"].startswith("cheers-ci-"):
            raise RuntimeError("Simulator identity no longer matches the ownership record")
        if device["state"] != "Shutdown":
            subprocess.run(["xcrun", "simctl", "shutdown", state["id"]], check=True, timeout=45)
        subprocess.run(["xcrun", "simctl", "delete", state["id"]], check=True, timeout=30)
    state["cleanup"] = "deleted"
    state_file.write_text(json.dumps(state, indent=2) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    provision = commands.add_parser("create")
    provision.add_argument("family", choices=DEVICE_TYPES)
    provision.add_argument("suite", choices=("unit", "iphone", "ipad", "gateway"))
    commands.add_parser("cleanup")
    args = parser.parse_args()
    root = runner_root()
    if args.command == "create":
        create(root, args.family, args.suite)
    else:
        cleanup(root)


if __name__ == "__main__":
    main()
