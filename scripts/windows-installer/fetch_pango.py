#!/usr/bin/env python3
"""Download and unpack the Pango DLLs pinned for the Windows installer."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import Sequence

sys.path.insert(0, str(Path(__file__).resolve().parent))

import build


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Fetch the pinned Pango DLLs")
    parser.add_argument("--cache", metavar="DIR", help="cache folder for downloaded packages")
    parser.add_argument("--output", metavar="DIR", help="folder to write the unpacked DLLs")
    args = parser.parse_args(argv)
    try:
        if args.output:
            build._require_pango_zstd()
        packages = build.load_pango_packages()
        cache = Path(args.cache) if args.cache else build.DEFAULT_PANGO_CACHE
        archives = [build.download_pango_package(package, cache) for package in packages]
        if args.output:
            output = Path(args.output)
            dlls = build.extract_pango_dlls(archives, output)
            print(f"Wrote {len(dlls)} DLLs to {output.resolve()}")
        else:
            print(f"Cached {len(archives)} packages in {cache.resolve()}")
    except build.BuildError as exc:
        print(f"Fetch failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
