#!/usr/bin/env python3
"""Retain hosted-CI app stacks without changing XCTest arguments or its result."""
import os
from pathlib import Path
import subprocess
import sys
import threading
import time


def collect_stacks(stopped, destination):
    while not stopped.wait(45):
        processes = subprocess.run(["pgrep", "-x", "Cheers"], capture_output=True, text=True, check=False)
        for pid in processes.stdout.split():
            executable = subprocess.run(["ps", "-p", pid, "-o", "comm="], capture_output=True, text=True, check=False).stdout.strip()
            if "/CoreSimulator/Devices/" not in executable or not executable.endswith("/Cheers.app/Cheers"):
                continue
            stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
            report = destination / f"{stamp}-{pid}.txt"
            with report.with_suffix(".log").open("w") as log:
                try:
                    subprocess.run(["sample", pid, "2", "-file", str(report)], stdout=log, stderr=subprocess.STDOUT, timeout=10, check=False)
                except (OSError, subprocess.TimeoutExpired) as error:
                    log.write(f"Process sampling unavailable: {error}\n")


def main():
    destination = Path(os.environ["RUNNER_TEMP"]) / "ios-process-samples"
    destination.mkdir(parents=True, exist_ok=True)
    stopped = threading.Event()
    sampler = threading.Thread(target=collect_stacks, args=(stopped, destination), daemon=True)
    sampler.start()
    try:
        return subprocess.run(sys.argv[1:], check=False).returncode
    finally:
        stopped.set()
        sampler.join()


if __name__ == "__main__":
    sys.exit(main())
