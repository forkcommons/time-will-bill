#!/usr/bin/env python3
"""Compare the old program's saved results with the new program, to the cent.

Usage:
  python compare.py                     # every scenario in scenarios/ that has results/old
  python compare.py --scenario rate_basic
  python compare.py --scenario scenarios/tax_two_compound.json --keep-new results/new

For each scenario compare.py:
  1. makes a temporary data folder and finds a free port,
  2. starts the new program (`twb`) on 127.0.0.1 with that folder and port,
  3. waits for GET /api/v1/health,
  4. runs new.py against it (new.py writes the same JSON shape as old.py),
  5. compares every value with results/old/<scenario>.json,
  6. prints only the differences and stops the program it started (by its PID).

Exit codes:
  0  no unknown differences (known old faults may be listed)
  1  an unknown difference, or the new program failed
  2  the new program (twb) is not built / cannot be started

known.json lists differences that are old FAULTS, not rules:
  [{"scenario": "...", "path": "bills[0].total_amount",
    "old": "10.00", "new": "10.01", "reason": "why the old value is wrong"}]
The values and the path must match exactly. Known differences are always
printed, never hidden; the coordinator decides what to do with them.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
REPO_ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
SCEN_DIR = os.path.join(HERE, "scenarios")
OLD_DIR = os.path.join(HERE, "results", "old")
NEW_SCRIPT = os.path.join(HERE, "new.py")
KNOWN_FILE = os.path.join(HERE, "known.json")

# GUESS: command line of the new program (not built yet). ARCHITECTURE.md says
# only the data folder, address and port come from the command line.
TWB_ARGS = ["--data", "{data}", "--listen", "127.0.0.1", "--port", "{port}"]
# Health door from parity/functions.csv F00708.
HEALTH_PATH = "/api/v1/health"

MISSING = "<missing>"


def find_twb():
    env = os.environ.get("TWB_BIN")
    if env:
        return env if os.path.isfile(env) else None
    names = ["twb.exe", "twb"] if os.name == "nt" else ["twb"]
    for folder in ("release", "debug"):
        for name in names:
            candidate = os.path.join(REPO_ROOT, "target", folder, name)
            if os.path.isfile(candidate):
                return candidate
    return shutil.which("twb")


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def wait_health(base_url: str, proc: subprocess.Popen, log_path: str, timeout: float = 30.0) -> bool:
    deadline = time.monotonic() + timeout
    url = base_url + HEALTH_PATH
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            return False
        try:
            with urllib.request.urlopen(url, timeout=2) as resp:
                if 200 <= resp.status < 300:
                    return True
        except Exception:
            time.sleep(0.2)
    return False


def flatten(value, prefix=""):
    """{json path: leaf} for every leaf in the result."""
    out = {}
    if isinstance(value, dict):
        if not value and prefix:
            out[prefix] = {}
        for key in sorted(value.keys()):
            child = f"{prefix}.{key}" if prefix else str(key)
            out.update(flatten(value[key], child))
    elif isinstance(value, list):
        if not value:
            out[prefix] = []
        for index, item in enumerate(value):
            child = f"{prefix}[{index}]"
            out.update(flatten(item, child))
    else:
        out[prefix] = value
    return out


def canon(value) -> str:
    return json.dumps(value, sort_keys=True, ensure_ascii=False)


def diff_results(old: dict, new: dict):
    old_flat = flatten(old)
    new_flat = flatten(new)
    diffs = []
    for path in sorted(set(old_flat) | set(new_flat)):
        a = old_flat.get(path, MISSING)
        b = new_flat.get(path, MISSING)
        if canon(a) != canon(b):
            diffs.append((path, a, b))
    return diffs


def load_known():
    if not os.path.exists(KNOWN_FILE):
        return []
    with open(KNOWN_FILE, encoding="utf-8") as handle:
        rows = json.load(handle)
    if not isinstance(rows, list):
        raise ValueError("known.json must be a list")
    return rows


def known_match(known_rows, scenario, path, old_value, new_value):
    for row in known_rows:
        if (
            row.get("scenario") == scenario
            and row.get("path") == path
            and canon(row.get("old")) == canon(old_value)
            and canon(row.get("new")) == canon(new_value)
        ):
            return row
    return None


def run_new(twb: str, scenario_path: str, new_out: str, keep_new: bool = False):
    """Start twb on a temp data folder and free port, run new.py, stop it by PID."""
    data_dir = tempfile.mkdtemp(prefix="twb_compare_new_")
    log_path = os.path.join(data_dir, "server.log")
    port = free_port()
    args = [twb] + [part.format(data=data_dir, port=port) for part in TWB_ARGS]
    create_no_window = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    env = dict(os.environ)
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    proc = None
    try:
        with open(log_path, "wb") as log_handle:
            proc = subprocess.Popen(
                args,
                stdout=log_handle,
                stderr=subprocess.STDOUT,
                env=env,
                creationflags=create_no_window,
            )
            base_url = f"http://127.0.0.1:{port}"
            if not wait_health(base_url, proc, log_path):
                tail = ""
                try:
                    with open(log_path, encoding="utf-8", errors="replace") as handle:
                        tail = "".join(handle.readlines()[-20:])
                except OSError:
                    pass
                return {"ok": False, "reason": "twb did not answer " + HEALTH_PATH,
                        "log": tail, "new": None}
            new_env = dict(env)
            new_env.setdefault("TWB_TEST_PASSWORD", "compare-test-pass")
            new_env.setdefault("TWB_ADMIN_USERNAME", "owner")
            new_env.setdefault("TWB_ADMIN_PASSWORD", "compare-test-pass")
            result = subprocess.run(
                [sys.executable, NEW_SCRIPT, scenario_path, "--url", base_url, "--out", new_out],
                capture_output=True,
                text=True,
                env=new_env,
                creationflags=create_no_window,
            )
            if result.returncode != 0:
                return {"ok": False, "reason": f"new.py exited {result.returncode}",
                        "log": (result.stdout or "") + (result.stderr or ""), "new": None}
            with open(new_out, encoding="utf-8") as handle:
                return {"ok": True, "reason": None, "log": "", "new": json.load(handle)}
    finally:
        if proc is not None and proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=10)
        if not keep_new:
            shutil.rmtree(data_dir, ignore_errors=True)


def scenario_files():
    if not os.path.isdir(SCEN_DIR):
        return []
    return sorted(os.path.join(SCEN_DIR, f) for f in os.listdir(SCEN_DIR) if f.endswith(".json"))


def pick_scenarios(args):
    if args.scenario:
        wanted = args.scenario
        if os.path.isfile(wanted):
            return [os.path.abspath(wanted)]
        name = wanted[:-5] if wanted.endswith(".json") else wanted
        path = os.path.join(SCEN_DIR, name + ".json")
        if not os.path.isfile(path):
            raise SystemExit(f"scenario not found: {wanted}")
        return [path]
    return scenario_files()


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description="Compare old and new program money results.")
    parser.add_argument("--scenario", help="one scenario name or json path (default: all)")
    parser.add_argument("--keep-new", action="store_true", help="keep the new program's temp data folder")
    parser.add_argument("--new-out", help="write the new program's result next to the comparison")
    args = parser.parse_args(argv)

    twb = find_twb()
    if not twb:
        print("twb not found. Build the new program first, or set TWB_BIN to its path.")
        print("(The old reference results are already in tools/compare/results/old/.)")
        return 2

    paths = pick_scenarios(args)
    if not paths:
        print("no scenarios found in", SCEN_DIR)
        return 1
    known_rows = load_known()
    total_unknown = 0
    total_known = 0
    failures = 0
    compared = 0

    for path in paths:
        name = os.path.splitext(os.path.basename(path))[0]
        old_path = os.path.join(OLD_DIR, name + ".json")
        if not os.path.isfile(old_path):
            print(f"{name}: missing old result {old_path}; run old.py --all first")
            failures += 1
            continue
        with open(old_path, encoding="utf-8") as handle:
            old = json.load(handle)
        with tempfile.TemporaryDirectory(prefix="twb_compare_out_") as out_dir:
            new_out = os.path.join(out_dir, name + ".json")
            outcome = run_new(twb, path, new_out, keep_new=args.keep_new)
            if args.new_out and outcome.get("new") is not None:
                os.makedirs(args.new_out, exist_ok=True)
                with open(os.path.join(args.new_out, name + ".json"), "w", encoding="utf-8") as handle:
                    json.dump(outcome["new"], handle, indent=2, sort_keys=True, ensure_ascii=False)
            if not outcome["ok"]:
                failures += 1
                print(f"{name}: RUN FAILED: {outcome['reason']}")
                if outcome.get("log"):
                    for line in outcome["log"].strip().splitlines()[-15:]:
                        print("   ", line)
                continue
            compared += 1
            diffs = diff_results(old, outcome["new"])
            unknown = []
            known_hits = []
            for diff_path, old_value, new_value in diffs:
                row = known_match(known_rows, name, diff_path, old_value, new_value)
                if row:
                    known_hits.append((diff_path, old_value, new_value, row))
                else:
                    unknown.append((diff_path, old_value, new_value))
            total_unknown += len(unknown)
            total_known += len(known_hits)
            if not diffs:
                print(f"{name}: no differences")
            else:
                print(f"{name}: {len(diffs)} differences, {len(known_hits)} known old faults, {len(unknown)} new")
                for diff_path, old_value, new_value in unknown:
                    print(f"  DIFF {diff_path}: old={canon(old_value)} new={canon(new_value)}")
                for diff_path, old_value, new_value, row in known_hits:
                    print(f"  KNOWN {diff_path}: old={canon(old_value)} new={canon(new_value)}")
                    print(f"        reason: {row.get('reason')}")

    print(
        f"checked {compared} scenarios: {total_unknown} unknown differences, "
        f"{total_known} known old faults, {failures} failed to run"
    )
    return 1 if (total_unknown or failures) else 0


if __name__ == "__main__":
    sys.exit(main())
