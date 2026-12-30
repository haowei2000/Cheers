#!/usr/bin/env python3
"""Report queue and stage timings from Actions REST job pages, including retries.

Input: gh api --paginate --slurp repos/OWNER/REPO/actions/runs/ID/jobs?filter=all
Uses job timestamps rather than workflow updated_at (which includes unrelated work).
"""

import argparse
import json
from datetime import datetime
from pathlib import Path


def seconds(start, end):
    if not start or not end:
        return None
    duration = (datetime.fromisoformat(end.replace("Z", "+00:00")) -
                datetime.fromisoformat(start.replace("Z", "+00:00"))).total_seconds()
    return duration if duration >= 0 else None


def stage(name):
    name = name.lower()
    if any(word in name for word in ("upload", "download", "package compiled", "restore products",
                                     "restore compatible compiled", "save verified compiled",
                                     "verify packaged inputs", "export", "retain", "ios-evidence")):
        return "artifacts"
    if "boot" in name or "switch from" in name:
        return "simulator_boot"
    if any(word in name for word in ("build for testing", "build (release", "compile native")):
        return "compilation"
    if "durable submission" in name:
        return "portable_checks"
    # Composite suite steps include setup, boot, tests and evidence. Do not
    # misrepresent their full duration as pure test execution.
    if name in ("run unit suite", "run iphone ui suite", "run ipad ui suite", "run real gateway suite"):
        return "suite_total"
    if any(word in name for word in ("run compiled", "test (unit", "test ipad", "native ios recovery")):
        return "tests"
    return "setup_and_other"


def analyze(pages):
    if isinstance(pages, dict):
        pages = [pages]
    jobs = [job for page in pages for job in page["jobs"] if job["name"].startswith("iOS ")]
    # GitHub assigns new job IDs to inherited results in a partial rerun, while
    # retaining the original execution timestamps. Do not count that work twice.
    first_attempt = {}
    for job in jobs:
        key = (job["name"], job.get("started_at"), job.get("completed_at"))
        attempt = job.get("run_attempt")
        if (type(attempt) is int and job.get("conclusion") not in (None, "skipped")
                and seconds(key[1], key[2]) is not None):
            first_attempt[key] = min(first_attempt.get(key, attempt), attempt)
    reports = []
    for job in jobs:
        key = (job["name"], job.get("started_at"), job.get("completed_at"))
        attempt = job.get("run_attempt")
        original = first_attempt.get(key)
        reused = type(attempt) is int and original is not None and original < attempt
        measured = not reused and job.get("conclusion") != "skipped"
        never_started = (job.get("conclusion") == "cancelled" and not job.get("steps")
                         and (job.get("runner_id") == 0 or job.get("runner_name") == ""))
        totals = {}
        for step in job.get("steps", []) if measured else []:
            # Skipped steps often have sentinel timestamps. Never count them
            # as measured execution or infer acceptance from their duration.
            if step.get("conclusion") in ("skipped", None):
                continue
            duration = seconds(step.get("started_at"), step.get("completed_at"))
            if duration is not None:
                category = stage(step["name"])
                totals[category] = totals.get(category, 0) + duration
        reports.append({
            "job": job["name"],
            "url": job["html_url"],
            "attempt": job.get("run_attempt"),
            "status": job.get("status"),
            "conclusion": job.get("conclusion"),
            "reused_from_attempt": original if reused else None,
            # Null means the API did not provide enough evidence.
            # Queued jobs can expose a placeholder started_at equal to
            # creation; this is not evidence that scheduling took zero time.
            "queue_seconds": (
                None if not measured or job.get("status") in ("queued", "waiting", "requested", "pending")
                else seconds(job.get("created_at"), job.get("completed_at") if never_started else job.get("started_at"))
            ),
            "execution_seconds": seconds(key[1], key[2]) if measured and not never_started else None,
            "stage_seconds": totals,
            **({"never_started": True} if never_started else {}),
        })
    return reports


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    args = parser.parse_args()
    print(json.dumps(analyze(json.loads(args.input.read_text())), indent=2))


if __name__ == "__main__":
    main()
