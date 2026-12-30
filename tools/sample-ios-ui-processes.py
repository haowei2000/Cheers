#!/usr/bin/env python3
"""Capture app stacks after XCTest reports unresponsiveness; preserve its result."""
import os
from pathlib import Path
import queue
import subprocess
import sys
import threading
import time


WARNINGS = (
    "unable to monitor animations", "unable to monitor event loop",
    "app event loop idle notification not received",
    "app animations complete notification not received",
    "failed to get matching snapshot", "application is not responding",
    "main thread is unresponsive",
)


def simulator_executable(pid):
    return subprocess.run(["ps", "-p", pid, "-o", "comm="], capture_output=True,
                          text=True, timeout=2, check=False).stdout.strip()


def simulator_processes():
    processes = subprocess.run(["pgrep", "-x", "Cheers"], capture_output=True,
                               text=True, timeout=2, check=False)
    selected = []
    for pid in processes.stdout.split():
        executable = simulator_executable(pid)
        if "/CoreSimulator/Devices/" in executable and executable.endswith("/Cheers.app/Cheers"):
            selected.append((pid, executable))
    return selected


def collect_stacks(stopped, requests, destination):
    sampled = set()
    while not stopped.is_set():
        request = requests.get()
        if request is None:
            break
        pid, executable = request
        if pid in sampled:
            continue
        sampled.add(pid)
        stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
        report = destination / f"{stamp}-{pid}.txt"
        with report.with_suffix(".log").open("w") as log:
            try:
                # Skip queued requests whose original executable has gone away.
                if simulator_executable(pid) != executable:
                    log.write("Target exited before stack capture\n")
                    continue
                # Avoid interrupting healthy startup. Once XCTest reports a
                # hang, collect fewer samples and allow time for symbolication.
                subprocess.run(["sample", pid, "2", "10", "-mayDie", "-file", str(report)],
                               stdout=log, stderr=subprocess.STDOUT, timeout=30, check=False)
            except (OSError, subprocess.TimeoutExpired) as error:
                log.write(f"Process sampling unavailable: {error}\n")


def main():
    destination = Path(os.environ["RUNNER_TEMP"]) / "ios-process-samples"
    destination.mkdir(parents=True, exist_ok=True)
    stopped = threading.Event()
    requests = queue.Queue()
    sampler = threading.Thread(target=collect_stacks, args=(stopped, requests, destination), daemon=True)
    sampler.start()
    try:
        with subprocess.Popen(sys.argv[1:], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, errors="replace", bufsize=1) as process:
            try:
                for line in process.stdout:
                    sys.stdout.write(line)
                    sys.stdout.flush()
                    if any(warning in line.lower() for warning in WARNINGS):
                        try:
                            for target in simulator_processes():
                                requests.put(target)
                        except (OSError, subprocess.TimeoutExpired) as error:
                            print(f"Process lookup unavailable: {error}", file=sys.stderr)
                return process.wait()
            except BaseException:
                process.kill()
                process.wait()
                raise
    finally:
        stopped.set()
        requests.put(None)
        sampler.join()


if __name__ == "__main__":
    sys.exit(main())
