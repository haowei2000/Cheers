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
    return (datetime.fromisoformat(end.replace("Z", "+00:00")) -
            datetime.fromisoformat(start.replace("Z", "+00:00"))).total_seconds()


def stage(name):
    name = name.lower()
    if any(word in name for word in ("upload", "download", "package compiled", "restore products", "export", "retain", "ios-evidence")):
        return "artifacts"
    if "boot" in name or "switch from" in name:
        return "simulator_boot"
    if any(word in name for word in ("build for testing", "build (release", "compile native")):
        return "compilation"
    if "durable submission" in name:
        return "portable_checks"
    if any(word in name for word in ("run compiled", "test (unit", "test ipad", "native ios recovery")):
        return "tests"
    return "setup_and_other"


def analyze(pages):
    if isinstance(pages, dict):
        pages = [pages]
    reports = []
    for page in pages:
        for job in page["jobs"]:
            if not job["name"].startswith("iOS "):
                continue
            totals = {}
            for step in job.get("steps", []):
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
                # Null means the API did not provide enough evidence.
                # Queued jobs can expose a placeholder started_at equal to
                # creation; this is not evidence that scheduling took zero time.
                "queue_seconds": (
                    None if job.get("status") in ("queued", "waiting", "requested", "pending")
                    else seconds(job.get("created_at"), job.get("started_at"))
                ),
                "execution_seconds": seconds(job.get("started_at"), job.get("completed_at")),
                "stage_seconds": totals,
            })
    return reports


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    args = parser.parse_args()
    print(json.dumps(analyze(json.loads(args.input.read_text())), indent=2))


if __name__ == "__main__":
    main()
