#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Rebuild tools/xtask/data/shard-timings.tsv from green full-tier CI runs.

    REPO=<owner>/<name> scripts/refresh-shard-timings.py RUN_ID [RUN_ID ...]

For each run it reads the log of every QEMU shard job (`gh api`), takes the
`[xtask] timing` lines, and writes the table: per scenario the median and
the maximum wall time and how many of the runs measured it.

What counts as a measurement:
  - only a run that is completed and green, and only its QEMU shard jobs;
  - only a row whose result is `pass` on its first attempt. A failed row is
    not counted. A `pass-retried` row is not counted: its wall time is the
    sum of the failed attempts and the passing one, not what one run of the
    scenario costs. A `rerun-pass` row (a timeout that passed its re-run)
    is not counted either, for the same reason. Runs from before the
    `attempts` column existed cannot show a retry, so their `pass` rows are
    taken as they are; the median absorbs the few that hide one.
  - only a scenario that exists in this checkout's default suite
    (`cargo xtask shard-coverage`), so a batch run's extra scenarios and
    removed scenarios leave no row.

The output depends only on the logs and the checkout: rows sorted by name,
the runs listed in the order given. `--logs DIR` keeps the downloaded logs
(and reads them from there if present), `--check` writes nothing and exits
1 if the table would change.
"""

import argparse
import json
import os
import re
import statistics
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TABLE = ROOT / "tools/xtask/data/shard-timings.tsv"
SHARD_JOB = re.compile(r"^QEMU Integration Tests \(shard (\d+)/(\d+)\)$")
# A log line: "<timestamp> [xtask] timing\t<scenario>\t<wall>\t<qemu>\t<build>\t<runs>\t<result>[\t<attempts>\t<first failure>]"
TIMING = re.compile(r"\[xtask\] timing\t(.+)$")


def gh(path: str) -> str:
    out = subprocess.run(["gh", "api", path], capture_output=True, text=True)
    if out.returncode != 0:
        sys.exit(f"gh api {path}: {out.stderr.strip()}")
    return out.stdout


def suite_scenarios() -> set:
    """The default suite's scenario names, from `cargo xtask shard-coverage 1`."""
    out = subprocess.run(
        ["cargo", "xtask", "shard-coverage", "1"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if out.returncode != 0:
        sys.exit(f"cargo xtask shard-coverage 1: {out.stderr.strip()[-2000:]}")
    names = {l.strip() for l in out.stdout.splitlines() if l.startswith("    ")}
    if len(names) < 100:
        sys.exit(f"only {len(names)} scenarios read from shard-coverage")
    return names


def timing_rows(log: str):
    """(scenario, wall seconds) for each counted row of one job's log."""
    for line in log.splitlines():
        m = TIMING.search(line)
        if not m:
            continue
        cols = m.group(1).rstrip("\r").split("\t")
        if len(cols) < 6:
            continue
        name, wall, result = cols[0], cols[1], cols[5]
        attempts = cols[6] if len(cols) > 6 else "1"
        if result != "pass" or attempts not in ("0", "1"):
            continue
        try:
            yield name, float(wall)
        except ValueError:
            continue


def run_measurements(repo: str, run_id: str, logs_dir):
    """One run: its date and {scenario: wall}. Exits if the run is not green."""
    run = json.loads(gh(f"repos/{repo}/actions/runs/{run_id}"))
    if run.get("status") != "completed" or run.get("conclusion") != "success":
        sys.exit(f"run {run_id} is {run.get('status')}/{run.get('conclusion')}: only green runs are measured")
    jobs = []
    page = 1
    while True:
        got = json.loads(gh(f"repos/{repo}/actions/runs/{run_id}/jobs?per_page=100&page={page}"))["jobs"]
        jobs += got
        if len(got) < 100:
            break
        page += 1
    shards = sorted(
        (int(m.group(1)), int(m.group(2)), j)
        for j in jobs
        if (m := SHARD_JOB.match(j["name"]))
    )
    if not shards:
        sys.exit(f"run {run_id} has no QEMU shard jobs: not a full-tier run")
    count = shards[0][1]
    if [s[0] for s in shards] != list(range(1, count + 1)) or any(s[1] != count for s in shards):
        sys.exit(f"run {run_id}: incomplete or mixed shard set {[(s[0], s[1]) for s in shards]}")
    walls = {}
    for index, _, job in shards:
        if job.get("conclusion") != "success":
            sys.exit(f"run {run_id} shard {index} is {job.get('conclusion')}")
        cached = logs_dir / f"{run_id}-shard{index}.log" if logs_dir else None
        if cached and cached.exists():
            log = cached.read_text(errors="replace")
        else:
            log = gh(f"repos/{repo}/actions/jobs/{job['id']}/logs")
            if cached:
                cached.write_text(log)
        rows = list(timing_rows(log))
        if not rows:
            sys.exit(f"run {run_id} shard {index}: no `[xtask] timing` lines in its log")
        for name, wall in rows:
            # One scenario runs in one shard; keep the first if a log repeats.
            walls.setdefault(name, wall)
    return run["created_at"][:10], walls


def render(run_ids, dates, per_run, suite) -> str:
    by_scenario = {}
    for walls in per_run:
        for name, wall in walls.items():
            if name in suite:
                by_scenario.setdefault(name, []).append(wall)
    first, last = min(dates), max(dates)
    when = first if first == last else f"{first} to {last}"
    ids = [" ".join(run_ids[i : i + 5]) for i in range(0, len(run_ids), 5)]
    head = [
        "# SPDX-License-Identifier: MPL-2.0",
        "# Per-scenario wall time on GitHub-hosted runners, for the shard balancer",
        "# (`shard_partition`). wall = build + image + QEMU, in seconds, as each shard",
        "# job's `[xtask] timing` lines print it. Median and maximum over the",
        f"# {len(run_ids)} green full-tier CI run(s) below ({when}), each scenario in the",
        "# shard it then ran in; `runs` is how many of them measured it. A row",
        "# counts only a `pass` on the first attempt: a failed, `pass-retried` or",
        "# `rerun-pass` row is not a measurement of one run.",
        "#   runs: " + ("\n#         ".join(ids)),
        "# A scenario with no row gets the default weight. To refresh:",
        "#   REPO=<owner>/<name> scripts/refresh-shard-timings.py <run id>...",
        "# This table sets no tier and no budget; `hosted-timings.tsv` does that.",
        "scenario\tmedian_wall_s\tmax_wall_s\truns",
    ]
    rows = [
        f"{name}\t{statistics.median(walls):.1f}\t{max(walls):.1f}\t{len(walls)}"
        for name, walls in sorted(by_scenario.items())
    ]
    return "\n".join(head + rows) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("runs", nargs="+", help="green full-tier CI run ids")
    ap.add_argument("--logs", type=Path, help="keep job logs here, and reuse them")
    ap.add_argument("--check", action="store_true", help="write nothing; exit 1 if the table would change")
    args = ap.parse_args()
    repo = os.environ.get("REPO")
    if not repo:
        sys.exit("set REPO=<owner>/<name>")
    if len(set(args.runs)) != len(args.runs) or not all(r.isdigit() for r in args.runs):
        sys.exit("run ids must be distinct numbers")
    if args.logs:
        args.logs.mkdir(parents=True, exist_ok=True)
    suite = suite_scenarios()
    dates, per_run = [], []
    for run_id in args.runs:
        date, walls = run_measurements(repo, run_id, args.logs)
        dates.append(date)
        per_run.append(walls)
        print(f"run {run_id} ({date}): {len(walls)} counted row(s)", file=sys.stderr)
    text = render(args.runs, dates, per_run, suite)
    measured = text.count("\n") - text.count("\n#") - 2
    print(f"{measured} of {len(suite)} suite scenarios measured", file=sys.stderr)
    if args.check:
        return 0 if TABLE.read_text() == text else 1
    TABLE.write_text(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
