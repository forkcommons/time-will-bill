# Setup files for Time Will Bill

This folder turns the `twb` program into setup files for Windows, macOS and Linux.
Every command reads `packaging/product.json` for the name, version and port.

The program itself is built by another part of the project (`crates/server`, binary `twb`).
Until that part exists, the build uses the small stand-in under `packaging/standin/`.
The stand-in has the same flags and the same health door: `--data`, `--port`, `--listen`,
`--no-browser`, `--version`, and `GET /api/v1/health`.

## Which command makes which file

Run the commands from the repository root. Files go into `packaging/dist/`.

| Command | File |
|---|---|
| `python packaging/build.py windows --version 0.1.0` | `packaging/dist/TimeWillBill-0.1.0-windows-x64-setup.exe` |
| `python packaging/build.py linux --arch amd64 --version 0.1.0` | `packaging/dist/TimeWillBill-0.1.0-linux-amd64.deb`, `.rpm` and `.tar.gz` |
| `python packaging/build.py linux --arch arm64 --version 0.1.0` | `packaging/dist/TimeWillBill-0.1.0-linux-arm64.deb`, `.rpm` and `.tar.gz` |
| `python packaging/build.py linux --arch all --version 0.1.0` | all six Linux files |
| `python packaging/build.py macos --arch arm64 --version 0.1.0` (on a Mac) | `packaging/dist/TimeWillBill-0.1.0-macos-arm64.pkg` |
| `python packaging/build.py macos --arch x64 --version 0.1.0` (on an Intel Mac) | `packaging/dist/TimeWillBill-0.1.0-macos-x64.pkg` |
| `packaging/sign-release.sh <ssh-private-key> packaging/dist` | `SHA256SUMS` and `SHA256SUMS.sig` in `packaging/dist/` |
| `packaging/macos/sign.sh <unsigned.pkg>` (on a Mac with Apple secrets) | signed, notarized and stapled `.pkg` |
| `packaging/verify-release.sh <allowed_signers> <identity> packaging/dist` | checks the signature and all files |

Add `--binary PATH` to use a ready `twb` program file, or `--standin` to force the stand-in.
When `crates/server` exists, the build uses `cargo build -p twb-server` automatically.
On a Linux computer the Linux build uses native `cargo build`; from Windows it uses
`cargo zigbuild` with glibc 2.28.

Tools: Rust (`cargo`, plus `zig` and `cargo-zigbuild` for Linux cross builds), Inno Setup 6 or 7
(`iscc`) on Windows, `nfpm` for `.deb` and `.rpm`, and `pkgbuild` on macOS.

## Windows

`packaging/windows/TimeWillBill.iss` is the Inno Setup script.
`packaging/windows/service/` is a small Windows service host (`twb-service.exe`) with no other libraries.

The one setup file has two modes:

- **One person, no admin rights:** installs into the person's Programs folder, data in
  `%LOCALAPPDATA%\Time Will Bill\data`, starts with the person's Windows sign-in (HKCU Run),
  and adds a Start menu link to `http://localhost:<port>/`. No service and no firewall rule.
- **Office mode (all users):** installs into Program Files, data in `%ProgramData%\Time Will Bill`,
  and makes the `TimeWillBill` Windows service. The service runs as Local Service, starts at boot,
  and restarts on failure (10 s, 30 s, 60 s). The wizard asks: only this computer (`127.0.0.1`)
  or the office network (`0.0.0.0` plus a firewall rule for local subnet and the TCP port).
  `twb-service.exe` reads `service.json` next to itself and runs
  `twb --data DIR --port PORT --listen ADDR --no-browser`.

Data folder permissions in office mode are only SYSTEM, Administrators and Local Service.
The Start menu link opens the local address. When the first setup is open, the setup asks
`twb.exe setup-link --data <data folder>` for the one-time setup link and opens it; the finish
page shows that link. A silent setup opens nothing. The finish page shows the network address
when the office network choice is on.

**Update:** run the new setup file. It reads its saved settings from the registry
(`HKCU\Software\Time Will Bill` or `HKLM\Software\Time Will Bill`, plus `install.json` in the
app folder for tools), keeps the data folder, port and address choice, stops the running app
or service, replaces the files, writes the new `install.json`, and starts the service again.
The one-person mode keeps its Run entry and link. A silent one-person update leaves the app
stopped; the Run entry starts it at the next sign-in, or run `twb.exe` now.

**Remove:** removes the service, firewall rule, Run entry and Start menu link.
The data folder is kept. The uninstaller asks before it deletes the data; in a silent remove
the answer is "No" (keep the data), and the uninstall log records where the data is.

Silent options for tests: `/VERYSILENT /CURRENTUSER` (one person) or `/ALLUSERS` (office),
`/DIR=<app folder>`, `/DATA=<data folder>`, `/PORT=<port>`, `/NETWORK=1` (office network in
office mode), `/LOG=<file>`. `packaging/test/windows-test.ps1` tries the one-person flow and
`packaging/test/windows-service-test.ps1` tries the office service flow (local-only address).

## macOS

`packaging/build.py macos` makes a `.pkg` that installs:

- `/Applications/Time Will Bill.app` with `Contents/MacOS/TimeWillBill` (launcher) and
  `Contents/MacOS/twb` (program).
- `/Library/LaunchAgents/org.forkcommons.timewillbill.plist`, which starts the app launcher
  with `--background` at login and keeps it running. The launcher starts `twb` with
  `--data "$HOME/Library/Application Support/Time Will Bill" --port 8088 --listen 127.0.0.1 --no-browser`.

Opening the app starts `twb` in the background if the health door does not answer, waits for it,
and opens the browser. While the first setup is open, it reads `setup.link` from the data folder
and opens that link; otherwise it opens `http://127.0.0.1:8088/`. The app has no Dock icon (`LSUIElement`).
Data is in `~/Library/Application Support/Time Will Bill`.

`packaging/macos/sign.sh` signs every Mach-O file and the app with Developer ID Application and
hardened runtime, builds the package again, signs it with Developer ID Installer, notarizes,
staples, and checks the result with `codesign`, `pkgutil`, `spctl`, `stapler` and `notarytool`.
Use the same secret names as the CuePorch signing job:

```
RUNNER_TEMP
MACOS_CERT_APP_P12_BASE64
MACOS_CERT_INSTALLER_P12_BASE64
MACOS_CERT_P12_PASSWORD
APPLE_TEAM_ID
APPLE_API_KEY_P8_BASE64
APPLE_API_KEY_ID
APPLE_API_ISSUER_ID
```

Optional: `UNSIGNED_PKG`, `SIGNED_DIR`, `APP_IDENTITY`, `INSTALLER_IDENTITY`.
The script never prints a secret. It finds the two Developer ID identities in the temporary keychain
and checks that they belong to `APPLE_TEAM_ID`.

`packaging/macos/uninstall.sh` removes the app and the LaunchAgent and keeps the data.
`packaging/test/macos-test.sh` tries install, start, health, restart, update, remove on a Mac runner.

## Linux

Packages install:

- `/usr/bin/twb`
- `/usr/bin/twb-configure` (the guided question script)
- `/lib/systemd/system/twb.service`
- guides and `LICENSE` in `/usr/share/doc/twb/`

The service runs as the system user `twb` and group `twb`, data in `/var/lib/twb`,
listening on `127.0.0.1:8088` only and trusting `127.0.0.1` as its proxy (`--trusted-proxy 127.0.0.1`),
with systemd limits: no new privileges, read-only system,
private tmp and devices, restricted address families, no capabilities, memory/CPU file/task
limits, and `MemoryMax=2G`. It restarts on failure.

The `.tar.gz` has the same files plus `install.sh`:
`sudo ./install.sh` installs and starts, then prints the one-time setup link from
`twb setup-link --data /var/lib/twb` (run as the service user `twb`), and
`sudo ./install.sh --uninstall` removes the program and keeps `/var/lib/twb`.

Package scripts stop the service before replacing `twb` and restart it after. Remove stops and
disables the service and keeps `/var/lib/twb` and the `twb` user.

The two guides are in `packaging/linux/` (and in `/usr/share/doc/twb/`):

- `GUIDE-RENTED-SERVER.md` — rented server with Caddy and automatic https.
- `GUIDE-OFFICE-TUNNEL.md` — office computer with a Cloudflare tunnel.

Both use `sudo twb-configure`. It asks the way (Caddy or Cloudflare tunnel), the public address,
and the tunnel token (hidden) when needed. For Caddy it writes `/etc/caddy/twb.caddy`, adds an
import line to `/etc/caddy/Caddyfile` (keeping other sites and saving a backup of an old file),
and checks the result with `caddy validate`. For a tunnel it writes `/etc/cloudflared/token.env`
(mode 600) and `/etc/systemd/system/cloudflared.service`. Then it starts the manager.
No hand editing.

## Checksums and signature

`packaging/sign-release.sh` writes `SHA256SUMS` for every file in the release folder and signs it
with an SSH signing key (`ssh-keygen -Y sign -n file`), giving `SHA256SUMS.sig`.
No key is made or stored here. `packaging/CHECK.md` is the guide for a person who downloads the files.
`packaging/verify-release.sh` does the same checks in one command.

## Workflow

`.github/workflows/packages.yml` runs only by hand (`workflow_dispatch`). It builds version 0.1.0
and 0.1.1 and tries install, start, health check, making a file in the data folder, restart,
update, remove, and data still there on:

- `windows-latest` (one-person mode and office service mode, local address only)
- `ubuntu` (`.deb`, plus the `.tar.gz` install script; `.rpm` is built but not installed on Ubuntu)
- `macos-15` (arm64)
- `macos-15-intel` (x64; if GitHub still has this runner label)

It does not sign and does not publish.
