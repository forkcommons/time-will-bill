# Time Will Bill (`v0.1.1`)

Self-hosted, open-source time tracking, expense management, and billing built by **Fork Commons** as a permanent, private alternative to per-seat cloud trackers.

**[Website](https://forkcommons.github.io/time-will-bill/)** · **[User Manual & Architecture Guide](docs/USER-MANUAL.md)** · **[Downloads (`v0.1.1`)](https://github.com/forkcommons/time-will-bill/releases/tag/v0.1.1)** · **[Release Status](docs/release-status.md)** · **[Changelog](CHANGELOG.md)**

---

## What It Does

Time Will Bill runs as a single self-hosted executable (`twb`) with an embedded React + TypeScript interface and one SQLite database file (`twb.db`), accompanied by native timer clients for browsers and desktops:

- **Time & idle sync:** Live timer across web tabs, browser toolbar (`extension/`), and desktop tray (`desktop/`), daily/weekly timesheets, calendar view, rounding, and server-authoritative "Still working?" idle confirmation.
- **Rates & exact money (`Dec4`):** Fixed-point integer arithmetic (`MONEY.md`) across hourly, fixed-fee, monthly retainer, and milestone billing; multi-tier rate precedence with entry snapshots; expenses, mileage, and compiled receipt PDFs.
- **Invoices & payments:** Unbilled time/expense selection with draft locking, recurring invoices, quotes, credit notes, discounts, two compound/per-line taxes, pure-Rust PDF rendering (`twb-pdf`), client portal links, Stripe/PayPal/Mollie checkout, and Peppol e-invoicing.
- **Operations & control:** Role-based price/cost redaction, Argon2id + TOTP 2FA, OIDC/SAML/LDAP SSO, REST API (`/api/v1/*`, `/api/docs/`), signed webhooks, MCP server (`/mcp` & stdio), full `.zip` backup/restore, and Harvest migration import.

> **Branch note:** **`rebuild`** is the current default branch (Rust + TypeScript + SQLite). Branch `main` retains the earlier Python implementation strictly as historical reference.

---

## Quick Start

Install the signed **`v0.1.1`** packages from [Releases](https://github.com/forkcommons/time-will-bill/releases/tag/v0.1.1), or build from source (Rust stable edition 2024, Node.js 24+, Python 3.10+):

```bash
# 1. Build the embedded React/TypeScript web UI
npm --prefix web ci
npm --prefix web run build

# 2. Build and run the server binary
cargo build --release -p twb-server
./target/release/twb --data ./data --listen 127.0.0.1 --port 8088
```

On first launch, Time Will Bill opens the initial office setup screen (or prints a one-time setup link via `twb setup-link --data ./data`).

---

## Platforms & Project Status (`v0.1.1`)

| Component | Target | Status | Package / Directory |
|---|---|---|---|
| Server + Web UI (`twb`) | Windows x64 | **Built in** (Azure Authenticode signed) | `TimeWillBill-0.1.1-windows-x64-setup.exe` |
| Desktop Tray App (Tauri v2) | Windows x64 | **Built in** (Azure Authenticode signed) | `TimeWillBill-Desktop-0.1.1-windows-x64-setup.exe` |
| Server + Web UI (`twb`) | macOS Apple Silicon (`arm64`) | **Built in** (Apple signed, notarized, stapled) | `TimeWillBill-0.1.1-macos-arm64.pkg` |
| Server + Web UI (`twb`) | macOS Intel (`x86_64`) | **Not supported** | Excluded from builds |
| Server + Web UI (`twb`) | Linux (`amd64`) | **Built in** (hardened `systemd`) | `.deb`, `.rpm`, `.tar.gz` |
| Browser Extension (MV3) | Chrome, Edge & Firefox | **Built in** | `TimeWillBill-0.1.1-extension-{chrome,firefox}.zip` |
| Mobile App (iOS / Android) | Phones & tablets | **Planned for v1.1** | Web UI runs in mobile browsers today |

Third-party payment gateways, email relays, accounting exports, and external SSO use operator-supplied credentials; external service connectors (including `tools/zapier/`) are tested locally against synthetic API stand-ins. See [docs/release-status.md](docs/release-status.md) for the complete maturity matrix.

---

## Documentation

- **[User Manual & Architecture Guide (`docs/USER-MANUAL.md`)](docs/USER-MANUAL.md)** — plain-language user guide, admin operations & recovery, and system architecture with SVG + Mermaid diagrams.
- **[Agent API & Access Control Guide (`docs/AGENT-API.md`)](docs/AGENT-API.md)** and **[Install Manifest (`v0.1.1`)](install-manifest.json)** — Level 1 installability for `v0.1.1` plus Level 3 agent discovery, default-off MCP policy, human-only gate, `twb doctor --json`, and audit trail on unreleased `rebuild`.
- **[Release Status (`docs/release-status.md`)](docs/release-status.md)** — verified capability matrix, privacy policy, and platform scope.
- **[Architecture Contract (`ARCHITECTURE.md`)](ARCHITECTURE.md)** — 7-layer crate rules, single-writer table invariants, security model, and API conventions.
- **[Money Specification (`MONEY.md`)](MONEY.md)** — fixed-point `Dec4` math, rounding, tax, and invoice formulas.
- **[Packaging Guide (`packaging/README.md`)](packaging/README.md)** — Windows, Apple Silicon macOS, and Linux packaging and verification scripts.

---

## Verification Checks

```bash
python tools/check_versions.py
python tools/check_tables.py
python tools/check_parity.py
python tools/compare/compare.py

cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

npm --prefix web run check
npm --prefix extension run test
npm --prefix desktop run test
cargo test --manifest-path desktop/src-tauri/Cargo.toml
```

---

## Contributing & License

Contributions are welcome — see the [Fork Commons Contributing Guide](https://github.com/forkcommons/.github/blob/main/CONTRIBUTING.md) and open issues in this repository.

Licensed under **[GPL-3.0-only](LICENSE)**.
