# Windows installer

This folder builds the Windows setup file.

## Build

You need Python 3.11, `uv`, Node.js with npm, and Inno Setup 6.3 or newer (`iscc` on PATH).

1. Put the WinSW v2.12.0 SHA-256 in `WINSW_SHA256` in `build.py`. The build stops if it is empty.
2. Run from the repo root:

   ```powershell
   python scripts/windows-installer/build.py
   ```

   Add `--pango C:\path\to\dlls` to include Pango DLLs for PDFs.

The build uses `git archive HEAD` for the app, so commit the app changes first. It writes a clean stage in `build/windows-installer/` (ignored by Git) and prints the installer path, size, and SHA-256. The installer is `build/windows-installer/<short_name>-Setup-<version>.exe`.

`product.json` is the one place for name, short name, version, publisher, and default port. `build.py` reads it, passes the values to Inno Setup with `/D`, and copies it next to `server.py`.

## Layout

The installer copies to `%ProgramFiles%\<name>`:

- `program\` - the app, `server.py`, `product.json`, migrations, translations, and licenses
- `python\` - the standalone Python 3.11 runtime and installed packages
- `service\<short_name>.exe` - WinSW, plus a generated service XML
- `pango\` - optional PDF DLLs
- `THIRD-PARTY-NOTICES` - notices for WinSW and Python

It keeps data in `%ProgramData%\<name>`:

- `timeandbilling.db`, `settings.json`, `uploads\`, `files\`, `static_uploads\`, `backups\`, `logs\`

Two junctions point the app back to data:

- `program\uploads` -> `%ProgramData%\<name>\files`
- `program\app\static\uploads` -> `%ProgramData%\<name>\static_uploads`

For an unattended test of a new install, pass `/ANSWERS=<json>` with `/VERYSILENT`. The JSON has `username`, `password`, `company_name`, `currency`, and `network`.

## Tests

```powershell
$env:PYTHONPATH = 'C:/dev/time-and-billing-notes/test-helpers'
C:/dev/time-and-billing/.venv/Scripts/python.exe -B -m pytest tests/test_windows_installer_files.py -q --no-cov --color=no -p no:cacheprovider -p fastsqlite -n 4
```
