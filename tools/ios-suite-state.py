#!/usr/bin/env python3
"""Retain proven iOS suite results only within one Actions run and source SHA.

This is a same-run retry checkpoint, never a cross-revision test-result cache.
Only a suite whose execution, cleanup and evidence steps succeeded is recorded.
"""

import argparse
import importlib.util
import json
import os
import re
from pathlib import Path
import sys

SPEC = importlib.util.spec_from_file_location("ios_summary", Path(__file__).with_name("check-ios-test-summary.py"))
summary_check = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(summary_check)
SUITES = tuple(summary_check.MINIMUM_TESTS)


def identity():
    values = {"run_id": os.environ["GITHUB_RUN_ID"], "sha": os.environ["GITHUB_SHA"],
              "products_key": os.environ["CHEERS_IOS_PRODUCTS_KEY"]}
    if not values["run_id"].isdecimal() or not values["products_key"]:
        raise ValueError("missing run or compiled-product identity")
    return {"version": 1, **values}


def attempt():
    value = int(os.environ["GITHUB_RUN_ATTEMPT"])
    if value < 1:
        raise ValueError("invalid run attempt")
    return value


def validate_record(record, suite, expected, report_attempt):
    if record.get("status") == "failed":
        outcome = record.get("step_outcome", "missing")
        if outcome == "success":
            raise ValueError(f"{suite}: worker step succeeded but its checkpoint is missing or invalid")
        cases = record.get("failed_tests", [])
        detail = f" ({', '.join(cases)})" if cases else ""
        raise ValueError(f"{suite}: worker step outcome={outcome}{detail}. See iOS Acceptance Worker, attempt {report_attempt}")
    if record.get("status") != "passed":
        raise ValueError(f"{suite}: missing or invalid suite result")
    if record.get("identity") != expected or record.get("suite") != suite:
        raise ValueError(f"{suite}: checkpoint identity mismatch")
    if type(record.get("attempt")) is not int or record["attempt"] != report_attempt:
        raise ValueError(f"{suite}: checkpoint attempt mismatch")
    evidence_attempt = record.get("evidence_attempt")
    if type(evidence_attempt) is not int or not 1 <= evidence_attempt <= report_attempt:
        raise ValueError(f"{suite}: invalid evidence attempt")
    summary_check.verify(suite, [record.get("summary", {})])
    return record


def validate_report(report, expected, maximum_attempt):
    report_attempt = report.get("attempt")
    if (report.get("identity") != expected or type(report_attempt) is not int
            or not 1 <= report_attempt <= maximum_attempt):
        raise ValueError("suite report belongs to another run, revision, products or attempt")
    return report_attempt


def previous_success(directory, suite, expected, current_attempt):
    """Use only validated prior attempts; malformed or foreign reports fail closed."""
    matches = []
    for path in sorted(directory.rglob("report.json")):
        report = json.loads(path.read_text())
        report_attempt = validate_report(report, expected, current_attempt - 1)
        record = report.get("suites", {}).get(suite, {})
        if record.get("status") != "passed":
            continue
        matches.append((report_attempt, validate_record(record, suite, expected, report_attempt)))
    # Per-suite checkpoints are uploaded immediately, so a later worker loss
    # need not discard completed suites whose evidence is already retained.
    for path in sorted(directory.rglob(f"{suite}.json")):
        record = json.loads(path.read_text())
        record_attempt = record.get("attempt")
        validate_report({"identity": record.get("identity"), "attempt": record_attempt},
                        expected, current_attempt - 1)
        matches.append((record_attempt, validate_record(record, suite, expected, record_attempt)))
    return max(matches, key=lambda item: item[0])[1] if matches else None


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def prepare(root, suite):
    expected, current_attempt = identity(), attempt()
    suite_root = root / "ios-suites" / suite
    suite_root.mkdir(parents=True, exist_ok=True)
    if Path(os.environ["RUNNER_TEMP"]).resolve() != suite_root.resolve():
        raise ValueError("suite temporary directory is not isolated")
    # Existing native clients use RUNNER_TEMP to locate the shared test products.
    products = suite_root / "cheers-ios-debug"
    if products.exists() or products.is_symlink():
        raise ValueError("suite products path already exists")
    products.symlink_to(root / "cheers-ios-debug", target_is_directory=True)
    previous = previous_success(root / "ios-previous-results", suite, expected, current_attempt)
    if previous:
        record = {**previous, "attempt": current_attempt,
                  "reused_from_attempt": previous["evidence_attempt"]}
        write_json(root / "ios-current-results" / f"{suite}.json", record)
        print(f"{suite}: reuse proven result from attempt {record['evidence_attempt']} of this run/SHA")
    else:
        print(f"{suite}: execute on the current worker")
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
        output.write(f"reused={'true' if previous else 'false'}\n")


def record_success(root, suite):
    summaries = [json.loads(path.read_text()) for path in sorted(
        (root / "ios-suites" / suite / "ios-test-summaries").glob("*.json"))]
    summary_check.verify(suite, summaries)
    value = {"identity": identity(), "suite": suite, "status": "passed", "attempt": attempt(),
             "evidence_attempt": attempt(), "reused_from_attempt": None, "summary": summaries[0]}
    write_json(root / "ios-current-results" / f"{suite}.json", value)
    write_json(root / "ios-suite-checkpoints" / suite / f"attempt-{attempt()}" / f"{suite}.json", value)
    require({"identity": identity(), "attempt": attempt(), "suites": {suite: value}}, [suite])


def failed_tests(root, suite):
    """Report only XCTest method names, never assertion text or fixture data."""
    names = set()
    for path in (root / "ios-suites" / suite / "ios-test-summaries").glob("*.json"):
        try:
            summary = json.loads(path.read_text())
        except (OSError, ValueError):
            continue
        failures = summary.get("testFailures") if isinstance(summary, dict) else None
        if not isinstance(failures, list):
            continue
        for failure in failures:
            if isinstance(failure, dict):
                names.update(re.findall(r"\btest[A-Za-z0-9_]+\b", str(failure.get("testName", ""))))
    return sorted(names)


def collect(root):
    expected, current_attempt = identity(), attempt()
    records = {}
    for suite in SUITES:
        outcome = os.environ.get(f"{suite.upper()}_OUTCOME", "missing")
        path = root / "ios-current-results" / f"{suite}.json"
        if outcome == "success" and path.is_file():
            value = json.loads(path.read_text())
            try:
                records[suite] = validate_record(value, suite, expected, current_attempt)
                continue
            except ValueError as error:
                print(error, file=sys.stderr)
        records[suite] = {"status": "failed", "step_outcome": outcome,
                          "failed_tests": failed_tests(root, suite)}
    report = {"identity": expected, "attempt": current_attempt, "suites": records}
    path = root / "ios-suite-reports" / f"attempt-{current_attempt}" / "report.json"
    write_json(path, report)
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
        output.write(f"artifact=ios-suite-status-{current_attempt}\n")
    return report


def require(report, suites):
    expected = identity()
    report_attempt = validate_report(report, expected, attempt())
    messages = []
    for suite in suites:
        record = validate_record(report.get("suites", {}).get(suite, {}), suite, expected, report_attempt)
        count = summary_check.verify(suite, [record["summary"]])
        source = (f"retained from attempt {record['evidence_attempt']} of this run/SHA"
                  if record.get("reused_from_attempt") else f"executed in attempt {record['evidence_attempt']}")
        messages.append(f"{suite}: {count} passed, zero failures/skips; {source}")
    text = "\n".join(messages) + "\n"
    print(text, end="")
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as output:
            output.write(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("prepare", "record", "collect", "require"))
    parser.add_argument("--suite", choices=SUITES)
    parser.add_argument("--reports", type=Path)
    args = parser.parse_args()
    root = Path(os.environ.get("CHEERS_IOS_WORKER_ROOT", os.environ["RUNNER_TEMP"]))
    if args.command in ("prepare", "record") and not args.suite:
        parser.error("--suite is required")
    if args.command == "prepare":
        prepare(root, args.suite)
    elif args.command == "record":
        record_success(root, args.suite)
    elif args.command == "collect":
        collect(root)
    else:
        reports = list((args.reports or root / "ios-suite-reports").rglob("report.json"))
        if len(reports) != 1:
            raise ValueError(f"expected one suite report, found {len(reports)}")
        require(json.loads(reports[0].read_text()), [args.suite] if args.suite else SUITES)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError) as error:
        raise SystemExit(str(error)) from None
