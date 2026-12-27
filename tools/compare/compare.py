#!/usr/bin/env python3
"""Compare the old program's saved results with the new program, to the cent.

Usage:
  python compare.py                     # every scenario in scenarios/ that has results/old
  python compare.py --scenario rate_basic
  python compare.py --scenario rate_basic --old-dir /tmp/old_copy   # to test that a wrong number fails

For each scenario compare.py:
  1. makes an empty temporary data folder and finds a free port on 127.0.0.1,
  2. starts `twb --no-browser --data <folder> --listen 127.0.0.1 --port <port>`,
  3. waits for GET /api/v1/health and makes the first setup through POST /api/v1/setup
     with the code of that folder (setup.code),
  4. runs new.py against it (new.py writes the same JSON shape as old.py),
  5. compares every value with results/old/<scenario>.json,
  6. prints only the differences and stops the program it started (by its PID),
     then removes the temporary folder.

Exit codes:
  0  no unknown differences and every known difference still occurs
  1  an unknown difference, a known difference that no longer occurs, a bad known
     reason, or the new program failed
  2  the new program (twb) is not built / cannot be started

known.json lists differences that are old FAULTS, not rules:
  [{"scenario": "...", "path": "bills[0].total_amount",
    "old": "10.00", "new": "10.01", "reason": "MONEY.md line 4: ..."}]
Each reason must point to a real line of MONEY.md (or a DECISION file in the
repository). The values and the path must match exactly, and a known difference
that no longer occurs is a failure.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import signal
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
MONEY_FILE = os.path.join(REPO_ROOT, "MONEY.md")

# The new program's command line (twb --help, Dec 26 2026).
TWB_ARGS = ["--no-browser", "--data", "{data}", "--listen", "127.0.0.1", "--port", "{port}"]
HEALTH_PATH = "/api/v1/health"
SETUP_STATE_PATH = "/api/v1/setup/state"
SETUP_PATH = "/api/v1/setup"

MISSING = "<missing>"

# The scenario clock is given to the new program in `TWB_TEST_NOW` (a debug build reads it).
# A release build ignores it: the new program then runs on this computer's day, and fields that
# depend on the day cannot be compared for that scenario.
DAY_SKIP_PATTERNS = [
    r"^clock$",
    r"^report\.today$",
    r"^bills\[\d+\]\.is_overdue$",
    r"^report\.milestones\[\d+\]\.is_overdue$",
    r"^report\.milestones\[\d+\]\.status$",
]
DAY_SKIP_RE = [re.compile(p) for p in DAY_SKIP_PATTERNS]


def prefix_matches(prefix: str, path: str) -> bool:
    """`bills[*].payments` matches `bills[0].payments` and its fields; a plain prefix matches itself,
    its fields and its list items."""
    rx = "^" + re.escape(prefix).replace(r"\*", r"\d+") + r"(\.|\[|$)"
    return re.match(rx, path) is not None


def skipped_path(path: str, not_compared=(), clock_applied=True) -> bool:
    if any(prefix_matches(prefix, path) for prefix in not_compared):
        return True
    if not clock_applied and any(rx.search(path) for rx in DAY_SKIP_RE):
        return True
    return False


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
            time.sleep(0.1)
    return False


def http_json(url: str, method="GET", body=None, headers=None):
    send = {"Accept": "application/json", "X-TWB": "compare"}
    if headers:
        send.update(headers)
    data = None
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        send["Content-Type"] = "application/json"
    req = urllib.request.Request(url, data=data, headers=send, method=method)
    try:
        with urllib.request.urlopen(req, timeout=20) as resp:
            raw = resp.read().decode("utf-8")
            return resp.status, (json.loads(raw) if raw else {})
    except urllib.error.HTTPError as exc:
        raw = exc.read().decode("utf-8", errors="replace")
        try:
            parsed = json.loads(raw) if raw else {}
        except json.JSONDecodeError:
            parsed = raw
        return exc.code, parsed


def first_setup(base_url: str, data_dir: str) -> tuple[bool, str]:
    """First setup through the real door, with the code written into this new data folder."""
    status, state = http_json(base_url + SETUP_STATE_PATH)
    if status != 200:
        return False, f"setup state -> {status}: {state}"
    if not state.get("needed", True):
        return False, "a new data folder already has a user"
    code_path = os.path.join(data_dir, "setup.code")
    try:
        with open(code_path, encoding="utf-8") as handle:
            code = handle.read().strip()
    except OSError as exc:
        return False, f"cannot read setup code: {exc}"
    username = os.environ.get("TWB_ADMIN_USERNAME", "owner")
    password = os.environ.get("TWB_ADMIN_PASSWORD", "compare-test-pass")
    status, reply = http_json(
        base_url + SETUP_PATH, method="POST",
        body={"office_name": "Compare Office", "username": username,
              "password": password, "code": code},
    )
    if status not in (200, 201):
        return False, f"setup -> {status}: {reply}"
    return True, ""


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


def date_token_forms(day_text: str):
    """The ways a date can appear in a document number: YYYYMMDD, YYMMDD, YYYY-MM-DD."""
    try:
        d = date_from_text(day_text)
    except Exception:
        return []
    return [
        d.strftime("%Y%m%d"),
        d.strftime("%y%m%d"),
        d.strftime("%Y-%m-%d"),
        d.strftime("%Y/%m/%d"),
    ]


def date_from_text(text: str):
    from datetime import date
    return date.fromisoformat(str(text)[:10])


def normalize_doc_number(value, old_clock: str, new_today: str):
    """Both programs put the day they run into the bill number; the old reference was
    frozen to the scenario clock and the new program runs on this computer's day."""
    if not isinstance(value, str):
        return value
    out = value
    for form in date_token_forms(old_clock):
        if form:
            out = out.replace(form, "<DAY>")
    for form in date_token_forms(new_today or ""):
        if form:
            out = out.replace(form, "<DAY>")
    return out


def scenario_test_now(scenario_path: str) -> str | None:
    """The scenario's clock as a UTC instant (`TWB_TEST_NOW`)."""
    try:
        with open(scenario_path, encoding="utf-8") as handle:
            sc = json.load(handle)
    except OSError:
        return None
    clock = str(sc.get("clock") or "2026-01-15T10:00:00")
    tz_name = (sc.get("office") or {}).get("timezone") or "UTC"
    try:
        from datetime import datetime, timezone
        from zoneinfo import ZoneInfo

        local = datetime.fromisoformat(clock)
        utc = local.replace(tzinfo=ZoneInfo(tz_name)).astimezone(timezone.utc)
        return utc.strftime("%Y-%m-%dT%H:%M:%SZ")
    except Exception:
        return None


def diff_results(old: dict, new: dict):
    not_compared = new.pop("not_compared", []) if isinstance(new, dict) else []
    old_flat = flatten(old)
    new_flat = flatten(new)
    diffs = []
    skipped = 0
    old_clock = old.get("clock") or ""
    new_today = (new.get("report") or {}).get("today") or ""
    # A debug build honours TWB_TEST_NOW, so both programs stand on the same day. A release build
    # ignores it; then the day-dependent fields are counted, not compared.
    clock_applied = not old.get("report", {}).get("today") or old.get("report", {}).get(
        "today"
    ) == (new.get("report") or {}).get("today")
    for path in sorted(set(old_flat) | set(new_flat)):
        if skipped_path(path, not_compared, clock_applied):
            skipped += 1
            continue
        a = old_flat.get(path, MISSING)
        b = new_flat.get(path, MISSING)
        if path.endswith(".invoice_number") or path.endswith(".invoice_number"):
            a = normalize_doc_number(a, old_clock, new_today)
            b = normalize_doc_number(b, old_clock, new_today)
        if canon(a) != canon(b):
            diffs.append((path, old_flat.get(path, MISSING), new_flat.get(path, MISSING)))
    return diffs, skipped


def load_known():
    if not os.path.exists(KNOWN_FILE):
        return []
    with open(KNOWN_FILE, encoding="utf-8") as handle:
        rows = json.load(handle)
    if not isinstance(rows, list):
        raise ValueError("known.json must be a list")
    return rows


def money_lines():
    try:
        with open(MONEY_FILE, encoding="utf-8") as handle:
            return handle.read().splitlines()
    except OSError:
        return []


def reason_is_true(reason: str, lines: list[str]) -> bool:
    """A reason must point to a real line of MONEY.md or to an existing DECISION file."""
    if not isinstance(reason, str) or not reason.strip():
        return False
    m = re.search(r"MONEY\.md\s+line\s+(\d+)", reason)
    if m:
        number = int(m.group(1))
        return 1 <= number <= len(lines) and bool(lines[number - 1].strip())
    for m in re.finditer(r"([A-Za-z0-9_./\\-]*DECISION[A-Za-z0-9_./\\-]*)", reason):
        candidate = m.group(1)
        for base in (REPO_ROOT, HERE, os.getcwd()):
            path = candidate if os.path.isabs(candidate) else os.path.join(base, candidate)
            if os.path.isfile(path):
                return True
    return False


def validate_known(known_rows) -> list[str]:
    lines = money_lines()
    problems = []
    for index, row in enumerate(known_rows):
        for key in ("scenario", "path", "old", "new", "reason"):
            if key not in row:
                problems.append(f"known[{index}] has no {key}")
        if not reason_is_true(row.get("reason", ""), lines):
            problems.append(
                f"known[{index}] {row.get('scenario')} {row.get('path')}: reason does not point "
                f"to a line of MONEY.md or a DECISION file: {row.get('reason')!r}"
            )
    return problems


def known_match(known_rows, scenario, path, old_value, new_value):
    for index, row in enumerate(known_rows):
        if (
            row.get("scenario") == scenario
            and row.get("path") == path
            and canon(row.get("old")) == canon(old_value)
            and canon(row.get("new")) == canon(new_value)
        ):
            return index, row
    return None


PORT_TAKEN = ("Only one usage of each socket address", "Address already in use")


def run_new(twb: str, scenario_path: str, new_out: str, keep_new: bool = False):
    """run_new_once, again when another program took the free port before twb could open it."""
    for _ in range(4):
        result = run_new_once(twb, scenario_path, new_out, keep_new)
        if result["ok"] or not any(text in result["log"] for text in PORT_TAKEN):
            break
    return result


def run_new_once(twb: str, scenario_path: str, new_out: str, keep_new: bool = False):
    """Start twb on an empty temp data folder and a free port, set it up, run new.py,
    stop it by its PID and remove the folder."""
    data_dir = tempfile.mkdtemp(prefix="twb_compare_new_")
    log_path = os.path.join(data_dir, "server.out")
    port = free_port()
    args = [twb] + [part.format(data=data_dir, port=port) for part in TWB_ARGS]
    no_window = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    new_group = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    env = dict(os.environ)
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    clock = scenario_test_now(scenario_path)
    if clock:
        # A debug build keeps this clock for the whole run; a release build ignores it.
        env["TWB_TEST_NOW"] = clock
    else:
        env.pop("TWB_TEST_NOW", None)
    proc = None
    try:
        with open(log_path, "wb") as log_handle:
            # A new process group lets us ask twb to stop cleanly (Ctrl+Break).
            # CREATE_NO_WINDOW would hide it from console control events.
            proc = subprocess.Popen(
                args,
                stdout=log_handle,
                stderr=subprocess.STDOUT,
                env=env,
                creationflags=new_group,
            )
            base_url = f"http://127.0.0.1:{port}"
            if not wait_health(base_url, proc, log_path):
                return {"ok": False, "reason": "twb did not answer " + HEALTH_PATH,
                        "log": tail_of(log_path), "new": None}
            good, why = first_setup(base_url, data_dir)
            if not good:
                return {"ok": False, "reason": why, "log": tail_of(log_path), "new": None}
            new_env = dict(env)
            new_env.setdefault("TWB_TEST_PASSWORD", "compare-test-pass")
            new_env.setdefault("TWB_ADMIN_USERNAME", "owner")
            new_env.setdefault("TWB_ADMIN_PASSWORD", "compare-test-pass")
            result = subprocess.run(
                [sys.executable, NEW_SCRIPT, scenario_path, "--url", base_url,
                 "--out", new_out, "--data", data_dir],
                capture_output=True,
                text=True,
                env=new_env,
                creationflags=no_window,
                timeout=180,
            )
            if result.returncode != 0:
                return {"ok": False, "reason": f"new.py exited {result.returncode}",
                        "log": (result.stdout or "") + (result.stderr or ""), "new": None}
            with open(new_out, encoding="utf-8") as handle:
                return {"ok": True, "reason": None, "log": "", "new": json.load(handle)}
    except subprocess.TimeoutExpired:
        return {"ok": False, "reason": "new.py timed out", "log": tail_of(log_path), "new": None}
    finally:
        stop_process(proc)
        if not keep_new:
            shutil.rmtree(data_dir, ignore_errors=True)


def tail_of(path: str) -> str:
    try:
        with open(path, encoding="utf-8", errors="replace") as handle:
            return "".join(handle.readlines()[-20:])
    except OSError:
        return ""


def stop_process(proc):
    if proc is None or proc.poll() is not None:
        return
    # Ask the program to stop cleanly (Ctrl+Break), then make sure it is gone.
    try:
        if os.name == "nt":
            proc.send_signal(signal.CTRL_BREAK_EVENT)
        else:
            proc.terminate()
    except Exception:
        try:
            proc.terminate()
        except Exception:
            pass
    try:
        proc.wait(timeout=3)
        return
    except subprocess.TimeoutExpired:
        pass
    try:
        proc.terminate()
        proc.wait(timeout=5)
    except Exception:
        try:
            proc.kill()
            proc.wait(timeout=5)
        except Exception:
            pass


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
    parser.add_argument("--old-dir", help="folder of the old reference results (default: results/old)")
    args = parser.parse_args(argv)

    old_dir = os.path.abspath(args.old_dir) if args.old_dir else OLD_DIR
    known_rows = load_known()
    problems = validate_known(known_rows)
    if problems:
        for line in problems:
            print("BAD KNOWN:", line)
        return 1

    twb = find_twb()
    if not twb:
        print("twb not found. Build the new program first, or set TWB_BIN to its path.")
        print("(The old reference results are already in tools/compare/results/old/.)")
        return 2

    paths = pick_scenarios(args)
    if not paths:
        print("no scenarios found in", SCEN_DIR)
        return 1
    total_unknown = 0
    total_known = 0
    failures = 0
    compared = 0
    same_count = 0
    allowed_count = 0
    wrong_count = 0
    skipped_total = 0
    seen_scenarios = set()
    matched_known = set()

    jobs = []
    for path in paths:
        name = os.path.splitext(os.path.basename(path))[0]
        seen_scenarios.add(name)
        old_path = os.path.join(old_dir, name + ".json")
        if not os.path.isfile(old_path):
            print(f"{name}: wrong (run failed): missing old result {old_path}; run old.py --all first")
            failures += 1
            continue
        with open(old_path, encoding="utf-8") as handle:
            old = json.load(handle)
        jobs.append((name, path, old))

    def run_job(job):
        name, path, old = job
        out_dir = tempfile.mkdtemp(prefix="twb_compare_out_")
        try:
            new_out = os.path.join(out_dir, name + ".json")
            outcome = run_new(twb, path, new_out, keep_new=args.keep_new)
            if args.new_out and outcome.get("new") is not None:
                os.makedirs(args.new_out, exist_ok=True)
                with open(os.path.join(args.new_out, name + ".json"), "w", encoding="utf-8") as handle:
                    json.dump(outcome["new"], handle, indent=2, sort_keys=True, ensure_ascii=False)
            return name, old, outcome
        finally:
            shutil.rmtree(out_dir, ignore_errors=True)

    import concurrent.futures
    workers = max(1, min(4, int(os.environ.get("TWB_COMPARE_JOBS", "4"))))
    with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
        results_in_order = list(pool.map(run_job, jobs))

    for name, old, outcome in results_in_order:
        if not outcome["ok"]:
            failures += 1
            print(f"{name}: wrong (run failed): {outcome['reason']}")
            if outcome.get("log"):
                for line in outcome["log"].strip().splitlines()[-15:]:
                    print("   ", line)
            continue
        compared += 1
        diffs, skipped = diff_results(old, outcome["new"])
        skipped_total += skipped
        unknown = []
        known_hits = []
        for diff_path, old_value, new_value in diffs:
            hit = known_match(known_rows, name, diff_path, old_value, new_value)
            if hit:
                index, row = hit
                matched_known.add(index)
                known_hits.append((diff_path, old_value, new_value, row))
            else:
                unknown.append((diff_path, old_value, new_value))
        total_unknown += len(unknown)
        total_known += len(known_hits)
        if unknown:
            wrong_count += 1
            label = "wrong"
        elif known_hits:
            allowed_count += 1
            label = "allowed"
        else:
            same_count += 1
            label = "same"
        extra = f", {skipped} fields not compared (no door or day-dependent)" if skipped else ""
        print(f"{name}: {label} ({len(known_hits)} allowed old faults, {len(unknown)} wrong{extra})")
        for diff_path, old_value, new_value in unknown:
            print(f"  DIFF {diff_path}: old={canon(old_value)} new={canon(new_value)}")
        for diff_path, old_value, new_value, row in known_hits:
            print(f"  KNOWN {diff_path}: old={canon(old_value)} new={canon(new_value)}")
            print(f"        reason: {row.get('reason')}")

    # A known difference that no longer occurs is a failure.
    unmatched = []
    for index, row in enumerate(known_rows):
        if row.get("scenario") in seen_scenarios and index not in matched_known:
            unmatched.append(row)
    for row in unmatched:
        print(
            f"KNOWN NO LONGER OCCURS: {row.get('scenario')} {row.get('path')} "
            f"old={canon(row.get('old'))} new={canon(row.get('new'))}"
        )

    print(
        f"checked {compared} scenarios: {same_count} same, {allowed_count} allowed, "
        f"{wrong_count} wrong, {failures} failed to run; "
        f"{total_unknown} unknown differences, {total_known} known old faults, "
        f"{skipped_total} fields not compared"
    )
    if unmatched:
        print(f"{len(unmatched)} known differences no longer occur")
        return 1
    return 1 if (total_unknown or failures) else 0


if __name__ == "__main__":
    sys.exit(main())
