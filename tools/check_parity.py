#!/usr/bin/env python3
"""Checks parity/<area>.csv against the program.

  python tools/check_parity.py [--area goals] [--describe describe.json]

A line of parity/<area>.csv is `id,where,note`. `where` holds one or more pointers, separated by `;`:
  route:GET /api/v1/x/{id}   column:table.column   screen:/path   test:twb-x::name   setting:key
  job:name   event:name   perm:name   kit:Part   file:rel/path   jstest:rel/test.ts::name
  merged:<id>   none:reason
Exit 1 when a pointer is wrong. A line of parity/functions.csv without `where` is open.
"""
import argparse, collections, csv, json, pathlib, re, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent


def read_csv(path):
    with open(path, encoding="utf-8-sig", newline="") as f:
        return list(csv.DictReader(f))


def describe(file):
    if file:
        raw = pathlib.Path(file).read_bytes()
        # Windows PowerShell writes redirected output as UTF-16.
        text = raw.decode("utf-16" if raw[:2] in (b"\xff\xfe", b"\xfe\xff") else "utf-8-sig")
    else:
        run = subprocess.run(["cargo", "run", "-q", "-j", "6", "-p", "twb-server", "--", "--describe"], cwd=ROOT,
                             capture_output=True, encoding="utf-8")
        if run.returncode:
            sys.exit("twb --describe failed:\n" + run.stderr[-3000:])
        text = run.stdout
    return json.loads(text)


def tests_in_source():
    """{"crate::test"} for every #[test] / #[..tokio::test] function."""
    found = set()
    attribute = re.compile(r"#\[\s*(?:[\w:]+::)?test\b[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*(?:pub\s+)?(?:async\s+)?fn\s+(\w+)")
    manifests = list(ROOT.glob("crates/**/Cargo.toml"))
    desktop_manifest = ROOT / "desktop/src-tauri/Cargo.toml"
    if desktop_manifest.is_file():
        manifests.append(desktop_manifest)
    for manifest in manifests:
        name = re.search(r'^name\s*=\s*"([^"]+)"', manifest.read_text(encoding="utf-8"), re.M)
        if not name:
            continue
        for part in ("src", "tests"):
            for source in (manifest.parent / part).rglob("*.rs"):
                found.update(f"{name[1]}::{t}" for t in attribute.findall(source.read_text(encoding="utf-8")))
    return found


def js_tests_in_source():
    """{"rel/path.test.ts::test name"} for every non-skipped Vitest test()/it() declaration."""
    found = set()
    block_comment = re.compile(r"/\*.*?\*/", re.S)
    pattern = re.compile(r"^\s*(?:it|test)(?!\.(?:skip|todo|only)\b)(?:\.\w+)?\s*\(\s*(['\"`])((?:\\.|(?!\1).)+)\1", re.M)
    for folder in ("extension/test", "desktop/test", "web/src"):
        base = ROOT / folder
        if not base.is_dir():
            continue
        for source in base.rglob("*.test.*"):
            rel = source.relative_to(ROOT).as_posix()
            text = block_comment.sub("", source.read_text(encoding="utf-8"))
            for match in pattern.finditer(text):
                found.add(f"{rel}::{match.group(2)}")
    return found


def shape(path):
    """/goals/:id, /goals/{id} and /goals/$id are the same screen."""
    return re.sub(r"(:\w+|\{[^}]*\}|\$\w+)", "*", path.rstrip("/")) or "/"


def screens_in_source():
    found = set()
    for index in ROOT.glob("web/src/areas/*/index.ts*"):
        found.update(shape(p) for p in re.findall(r"""\bpath\s*:\s*['"`]([^'"`]*)['"`]""", index.read_text(encoding="utf-8")))
    return found


def kit_parts():
    found = set()
    for source in ROOT.glob("web/src/kit/**/*.ts*"):
        found.add(source.stem)
        text = source.read_text(encoding="utf-8")
        found.update(re.findall(r"^export\s+(?:default\s+)?(?:async\s+)?(?:function|const|class)\s+(\w+)", text, re.M))
    return found


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument("--area")
    args.add_argument("--describe", help="the output of `twb --describe` in a file")
    args = args.parse_args()

    functions = read_csv(ROOT / "parity/functions.csv")
    ids = {f["id"] for f in functions}
    by_area = collections.defaultdict(list)
    for f in functions:
        by_area[f["area"]].append(f)
    if args.area and args.area not in by_area:
        sys.exit(f"no functions for area {args.area}")
    areas = [args.area] if args.area else sorted(by_area)

    d = describe(args.describe)
    known = {
        "route": {f'{r["method"]} {r["path"]}' for r in d["routes"]},
        "column": {f"{t}.{c}" for t, columns in d["tables"].items() for c in columns},
        "screen": screens_in_source(),
        "test": tests_in_source(),
        "setting": {s["key"] for s in d["settings"]},
        "job": {j["name"] for j in d["jobs"]},
        "event": set(d["events"]),
        "perm": {p["name"] for p in d["permissions"]},
        "kit": kit_parts(),
        "jstest": js_tests_in_source(),
        "merged": ids,
    }

    wrong_total = 0
    total = collections.Counter()
    print(f"{'area':18}{'all':>6}{'open':>7}{'wrong':>7}{'none':>6}{'done':>6}")
    for area in areas:
        file = ROOT / "parity" / f"{area}.csv"
        lines, wrong, mine = {}, [], {f["id"] for f in by_area[area]}
        for row in read_csv(file) if file.exists() else []:
            key = (row.get("id") or "").strip()
            if key not in mine:
                wrong.append(f"{key}: not a function of area {area}")
            elif key in lines:
                wrong.append(f"{key}: twice in the file")
            lines[key] = (row.get("where") or "").strip()
        count = collections.Counter()
        open_lines = []
        for f in by_area[area]:
            where = lines.get(f["id"], "")
            if not where:
                count["open"] += 1
                open_lines.append(f)
                continue
            bad, kinds = [], set()
            for pointer in filter(None, (p.strip() for p in where.split(";"))):
                kind, _, target = pointer.partition(":")
                target = target.strip()
                kinds.add(kind)
                if kind == "none":
                    ok = len(target) > 0
                elif kind == "file":
                    ok = (ROOT / target).is_file()
                elif kind == "test":
                    # The crate may be written twb-goals or twb_goals.
                    crate, _, test = target.partition("::")
                    ok = f"{crate.replace('_', '-')}::{test}" in known["test"]
                elif kind == "screen":
                    ok = shape(target) in known["screen"]
                else:
                    ok = target in known.get(kind, ()) and not (kind == "merged" and target == f["id"])
                if not ok:
                    bad.append(f'{f["id"]}: {pointer}')
            wrong.extend(bad)
            if not bad:
                count["none" if kinds == {"none"} else "done"] += 1
        count["all"] = len(by_area[area])
        count["wrong"] = len(wrong)
        wrong_total += len(wrong)
        total.update(count)
        print(f"{area:18}" + "".join(f"{count[k]:>{w}}" for k, w in (("all", 6), ("open", 7), ("wrong", 7), ("none", 6), ("done", 6))))
        for w in wrong:
            print(f"    wrong  {w}")
        if args.area:
            for f in open_lines:
                print(f'    open   {f["id"]}  {f["kind"]}: {f["function"]}  ({f["old"]})')
    if len(areas) > 1:
        print(f"{'TOTAL':18}" + "".join(f"{total[k]:>{w}}" for k, w in (("all", 6), ("open", 7), ("wrong", 7), ("none", 6), ("done", 6))))
    sys.exit(1 if wrong_total else 0)


if __name__ == "__main__":
    main()
