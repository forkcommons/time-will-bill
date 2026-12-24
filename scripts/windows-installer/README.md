# Windows installer

This folder builds the Windows setup file.

## Build

You need Python 3.11, `uv`, Node.js with npm, and Inno Setup 7.1 or newer (`iscc` on PATH). The default build also downloads Pango `.tar.zst` packages, which need Python 3.14 or newer for built-in zstd support.

1. Put the WinSW v2.12.0 SHA-256 in `WINSW_SHA256` in `build.py`. The build stops if it is empty.
2. Run from the repo root:

   ```powershell
   python scripts/windows-installer/build.py
   ```

   The build downloads the pinned packages in `pango-packages.json`, checks every SHA-256, caches them in `build/pango-cache/`, and includes their `ucrt64/bin/*.dll` files.

   Add `--pango C:\path\to\dlls` to use your own Pango DLLs, `--no-pango` to leave them out, or `--fast` for quicker test builds.

The build uses `git archive HEAD` for the app, so commit the app changes first. It writes a clean stage in `build/windows-installer/` (ignored by Git) and prints the installer path, size, and SHA-256. The installer is `build/windows-installer/<short_name>-Setup-<version>.exe`.

`product.json` is the one place for name, short name, version, publisher, and default port. `build.py` reads it, passes the values to Inno Setup with `/D`, and copies it next to `server.py`.

## Layout

The installer copies to `%ProgramFiles%\<name>`:

- `program\` - the app, `server.py`, `product.json`, migrations, translations, and licenses
- `python\` - the standalone Python 3.11 runtime and installed packages
- `service\<short_name>.exe` - WinSW, plus a generated service XML
- `pango\` - PDF DLLs (left out with `--no-pango`)
- `THIRD-PARTY-NOTICES` - notices for WinSW, Python, and the Pango packages

It keeps data in `%ProgramData%\<name>`:

- `timewillbill.db`, `settings.json`, `uploads\`, `files\`, `static_uploads\`, `backups\`, `logs\`
- After first setup, `backups\settings-copy.json` is a copy of `settings.json`
- An unfinished first setup moves an old database aside as `timewillbill.unfinished-<time>.db`

Two junctions point the app back to data:

- `program\uploads` -> `%ProgramData%\<name>\files`
- `program\app\static\uploads` -> `%ProgramData%\<name>\static_uploads`

For an unattended test of a new install, pass `/ANSWERS=<json>` with `/VERYSILENT`. The JSON has `username`, `password`, `company_name`, `currency`, and `network`.

Setup puts a link to the program in the Start menu and on the desktop.

## Setup modes

The setup chooses one mode at startup:

- **New:** no finished first setup. It asks for the first sign-in and business details.
- **Update:** settings, database, and `program\server.py` are present. It stops the app, saves the old folders, copies the new files, and updates the database.
- **Reattach:** settings and database are present but `program\server.py` is missing. It skips the questions, installs the program files, and updates the database.

Setup stops if the data folder is a junction or is owned by another account. A new setup secures the data folder before it copies files. If an update fails or is cancelled during file copy, the old folders are put back and the old service is started. A power loss during an update also rolls back. All modes use the same service and firewall step.

## Tests

```powershell
$env:PYTHONPATH = 'C:/dev/time-and-billing-notes/test-helpers'
C:/dev/time-and-billing/.venv/Scripts/python.exe -B -m pytest tests/test_windows_installer_files.py -q --no-cov --color=no -p no:cacheprovider -p fastsqlite -n 4
```
