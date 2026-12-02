#!/usr/bin/env python3
"""Compare two `fg route` binaries the way the machine allows: interleaved, repeated, paired.

    scripts/ab.py A B [--runs N] [--edition E] [--race R] [--class C] [--to-level L] [--effort X]

Runs A and B alternately (A B A B ...), so both see the same load, and reports each side's median
and range of wall seconds plus the plan each produced. The plan line and the route's JSON
fingerprint must match: an A/B where the plans differ is a quality change, not a speed change.
Exit status is 1 when the plans differ or a run failed, so a script can gate on it.

Run it with both sides the same binary first: whatever difference it reports is the noise floor.
"""

import argparse
import hashlib
import os
import statistics
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def plan(binary, args, routes, params):
    """One run: wall seconds, the planner's plan line, and the route's fingerprint."""
    cmd = [
        binary,
        "--edition",
        args.edition,
        "--routes",
        routes,
        "route",
        "--race",
        args.race,
        "--class",
        args.class_,
        "--to-level",
        str(args.to_level),
        "--effort",
        str(args.effort),
        "--name",
        "ab",
    ]
    for param in params:
        cmd += ["--param", param]
    start = time.perf_counter()
    done = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    wall = time.perf_counter() - start
    line = next(
        (
            l.strip()
            for l in (done.stdout + done.stderr).splitlines()
            if "level" in l and " -> " in l and " in " in l
        ),
        "",
    )
    path = os.path.join(ROOT, routes, "ab.json")
    digest = ""
    if os.path.exists(path):
        with open(path, "rb") as f:
            digest = hashlib.md5(f.read()).hexdigest()[:12]
    if done.returncode != 0 or not line:
        print(done.stdout[-800:], done.stderr[-800:], file=sys.stderr)
    return wall, line, digest, done.returncode


def summarise(name, walls):
    return "%-8s median %6.2fs  range %5.2f-%5.2f  n=%d" % (
        name,
        statistics.median(walls),
        min(walls),
        max(walls),
        len(walls),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("a")
    parser.add_argument("b")
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--edition", default="forever")
    parser.add_argument("--race", default="skyborne_horde")
    parser.add_argument("--class", dest="class_", default="hunter")
    parser.add_argument("--to-level", type=int, default=25)
    parser.add_argument("--effort", type=int, default=0)
    parser.add_argument(
        "--param",
        action="append",
        default=[],
        metavar="KEY=VALUE",
        help="planner parameter, given to both sides",
    )
    parser.add_argument(
        "--param-b",
        action="append",
        default=[],
        metavar="KEY=VALUE",
        help="planner parameter given to the B side alone (a knob sweep)",
    )
    parser.add_argument(
        "--plan-may-differ",
        action="store_true",
        help="a change meant to alter the guide: compare wall time only",
    )
    args = parser.parse_args()

    routes = ".scratch/ab-routes"
    os.makedirs(os.path.join(ROOT, routes), exist_ok=True)
    a_walls, b_walls = [], []
    plans = {"a": set(), "b": set()}
    digests = {"a": set(), "b": set()}
    failures = 0
    for round_ in range(args.runs):
        for name, binary, walls in (("a", args.a, a_walls), ("b", args.b, b_walls)):
            params = args.param + (args.param_b if name == "b" else [])
            wall, line, digest, code = plan(binary, args, routes, params)
            walls.append(wall)
            plans[name].add(line)
            digests[name].add(digest)
            failures += code != 0
            print("run %d %s %6.2fs %s" % (round_ + 1, name, wall, line), flush=True)

    print()
    print(summarise("A", a_walls))
    print(summarise("B", b_walls))
    delta = statistics.median(b_walls) - statistics.median(a_walls)
    spread = max(max(a_walls) - min(a_walls), max(b_walls) - min(b_walls))
    print(
        "B - A median: %+.2fs (%+.1f%%), larger within-side spread %.2fs"
        % (delta, 100.0 * delta / statistics.median(a_walls), spread)
    )
    if all(b < a for b in b_walls for a in a_walls) or all(
        b > a for b in b_walls for a in a_walls
    ):
        print("verdict: separated, every run of one side beats every run of the other")
    elif abs(delta) <= spread:
        print("verdict: inside the noise, the sides cannot be told apart")
    else:
        print("verdict: overlapping, the medians differ by more than the spread")
    print("plans A:", sorted(plans["a"]))
    print("plans B:", sorted(plans["b"]), "| same plan:", plans["a"] == plans["b"])
    print("routes  A:", sorted(digests["a"]), "B:", sorted(digests["b"]))
    if failures:
        print("failures:", failures)
    if args.plan_may_differ:
        return 1 if failures else 0
    return 1 if failures or plans["a"] != plans["b"] or digests["a"] != digests["b"] else 0


if __name__ == "__main__":
    sys.exit(main())
