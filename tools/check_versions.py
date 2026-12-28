#!/usr/bin/env python3
"""Verify that every Time Will Bill manifest, client, packaging script, and docs surface matches packaging/product.json version."""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def read_text(rel: str) -> str:
    return (ROOT / rel).read_text(encoding="utf-8")


def main() -> int:
    product = json.loads(read_text("packaging/product.json"))
    expected = str(product["version"]).strip()
    if not expected:
        print("FAIL: packaging/product.json version is empty", file=sys.stderr)
        return 1

    errors: list[str] = []

    def check_regex(rel: str, pattern: str, label: str) -> None:
        text = read_text(rel)
        m = re.search(pattern, text, re.MULTILINE | re.DOTALL)
        if not m:
            errors.append(f"{rel} ({label}): pattern not found")
            return
        got = m.group(1).strip()
        if got != expected:
            errors.append(f"{rel} ({label}): expected {expected!r}, got {got!r}")

    def check_json(rel: str, *keys: str) -> None:
        data = json.loads(read_text(rel))
        cur: object = data
        for k in keys:
            if not isinstance(cur, dict) or k not in cur:
                errors.append(f"{rel}: missing JSON key {'.'.join(keys)}")
                return
            cur = cur[k]
        if str(cur).strip() != expected:
            errors.append(f"{rel} ({'.'.join(keys)}): expected {expected!r}, got {cur!r}")

    def check_contains(rel: str, needle: str, label: str) -> None:
        path = ROOT / rel
        if not path.exists():
            errors.append(f"{rel}: file does not exist")
            return
        text = path.read_text(encoding="utf-8")
        if needle not in text:
            errors.append(f"{rel} ({label}): missing {needle!r}")

    # Rust manifests
    check_regex("Cargo.toml", r'\[workspace\.package\]\s+version\s*=\s*"([^"]+)"', "workspace version")
    check_regex("crates/pdf/Cargo.toml", r'\[package\].*?^version\s*=\s*"([^"]+)"', "package version")
    check_regex("crates/saml/Cargo.toml", r'\[package\].*?^version\s*=\s*"([^"]+)"', "package version")
    check_regex("desktop/src-tauri/Cargo.toml", r'\[package\].*?^version\s*=\s*"([^"]+)"', "package version")
    check_regex("packaging/windows/service/Cargo.toml", r'\[package\].*?^version\s*=\s*"([^"]+)"', "package version")
    check_regex("packaging/macos/launcher/Cargo.toml", r'\[package\].*?^version\s*=\s*"([^"]+)"', "package version")

    # Web, Desktop, Extension JSON manifests & lockfiles
    for pkg in ("web/package.json", "web/package-lock.json", "desktop/package.json", "desktop/package-lock.json", "extension/package.json", "extension/package-lock.json"):
        check_json(pkg, "version")
    check_json("desktop/src-tauri/tauri.conf.json", "version")
    check_json("extension/manifest.json", "version")

    # Installer / fallback constants / mocks
    check_regex("desktop/packaging/desktop.iss", r'#define\s+Version\s+"([^"]+)"', "Inno Version")
    check_regex("desktop/src/shared/config.ts", r"async function getAppVersion.*?return\s+'([^']+)';", "fallback app version")
    check_regex("web/src/areas/settings/mock.ts", r'app_version:\s*"([^"]+)"', "mock app_version")

    # Documentation & landing page surfaces
    check_contains("README.md", f"v{expected}", "release version link/label")
    check_contains("CHANGELOG.md", f"## [{expected}]", "changelog section")
    check_contains("docs/USER-MANUAL.md", f"v{expected}", "user manual version")
    check_contains("docs/release-status.md", expected, "release status version")
    check_contains("docs/index.html", f"v{expected}", "landing page version")
    check_contains("docs/assets/diagrams/system-context.svg", f"v{expected}", "SVG diagram version")
    check_contains("docs/assets/diagrams/release-signing-pipeline.svg", f"v{expected}", "SVG diagram version")
    check_contains("packaging/README.md", expected, "packaging README version")
    check_contains("packaging/CHECK.md", expected, "packaging CHECK version")
    check_contains("packaging/linux/GUIDE-RENTED-SERVER.md", expected, "Linux server guide version")
    check_contains("packaging/linux/GUIDE-OFFICE-TUNNEL.md", expected, "Linux tunnel guide version")
    check_contains("packaging/macos/sign.sh", expected, "macOS sign script example version")

    # Root & JS package license alignment
    for pkg_lic in ("web/package.json", "desktop/package.json", "extension/package.json"):
        lic = json.loads(read_text(pkg_lic)).get("license")
        if lic != "GPL-3.0-only":
            errors.append(f"{pkg_lic} (license): expected 'GPL-3.0-only', got {lic!r}")

    if errors:
        print(f"VERSION CHECK FAILED (expected {expected}):")
        for err in errors:
            print(f"  - {err}")
        return 1

    print(f"OK: all checked surfaces match version {expected}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
