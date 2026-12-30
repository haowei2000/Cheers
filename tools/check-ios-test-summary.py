#!/usr/bin/env python3
"""Require executed iOS coverage from xcresulttool's top-level summary.

Minimums retain the original coverage plus cancellation/identity regressions
and later-context/changed-policy/grant-conflict recovery and Session target cases.
Intentional baseline reductions require review; new tests can increase the count.
"""

import json
from pathlib import Path
import sys

MINIMUM_TESTS = {"unit": 76, "iphone": 11, "ipad": 11, "gateway": 2}


def verify(suite, summaries):
    if len(summaries) != 1:
        raise ValueError(f"{suite}: expected one test result summary, found {len(summaries)}")
    summary = summaries[0]
    fields = ("totalTestCount", "passedTests", "failedTests", "skippedTests")
    if any(type(summary.get(field)) is not int or summary[field] < 0 for field in fields):
        raise ValueError(f"{suite}: missing or invalid top-level test counts")
    if (summary.get("result") != "Passed" or summary["failedTests"] != 0
            or summary["skippedTests"] != 0 or summary["passedTests"] != summary["totalTestCount"]):
        raise ValueError(f"{suite}: failed, skipped or incomplete test execution")
    if summary["passedTests"] < MINIMUM_TESTS[suite]:
        raise ValueError(f"{suite}: {summary['passedTests']} passed; minimum is {MINIMUM_TESTS[suite]}")
    return summary["passedTests"]


def main():
    if len(sys.argv) != 3 or sys.argv[1] not in MINIMUM_TESTS:
        raise SystemExit("usage: check-ios-test-summary.py unit|iphone|ipad|gateway SUMMARY_DIRECTORY")
    suite, directory = sys.argv[1:]
    try:
        summaries = [json.loads(path.read_text()) for path in sorted(Path(directory).glob("*.json"))]
        count = verify(suite, summaries)
    except (OSError, ValueError) as error:
        raise SystemExit(str(error)) from None
    print(f"{suite}: {count} tests passed, zero failures or skips")


if __name__ == "__main__":
    main()
