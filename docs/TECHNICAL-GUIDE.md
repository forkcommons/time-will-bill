# Time Will Bill technical guide

Time Will Bill 0.1.0 is time tracking and billing software for small offices. Fork Commons makes it. It is free software under GPL-3.0. It is a changed version of TimeTracker 5.25.0 by Dries Peeters (DryTrix).

This guide is for the person who looks after the computers. It covers install, settings, update, backup, e-mail, sign-in, logs and uninstall. For the code layout, read [ARCHITECTURE.md](ARCHITECTURE.md).

The version number comes from `product.json`, `VERSION` and `setup.py`. All three say 0.1.0.

Two ways to install:

| Where | Folder | Data store |
| --- | --- | --- |
| Windows office PC | [scripts/windows-installer](../scripts/windows-installer/README.md) | SQLite file |
| Linux server, rented or in the office | [docker/server](../docker/server/README.md) | PostgreSQL 16 |

The Linux setup can serve the site in one of two ways. **public** means a rented server. Caddy gets and renews the HTTPS certificate. **tunnel** means an office Linux machine behind a Cloudflare tunnel. No ports open on that machine.

## 1. What you need

### Windows

- A 64-bit PC with Windows 10 build 17763 or later. The setup allows only `x64compatible` and sets `MinVersion=10.0.17763`.
- An administrator account on that PC. The setup needs admin rights to install the service and the firewall rule.
- The setup file `TimeWillBill-Setup-0.1.0.exe`.
- No Python on the PC. The setup includes its own Python 3.11 runtime in the program folder.
- A free TCP port. The setup tries port 8080 first, then the next ports up to 8099.

### Linux

- Docker Engine and the Docker Compose plugin, version 2 or later.
- The `od` and `base64` tools. The setup uses them to make random keys.
- The `docker/server` folder from the repository.
- For **public** mode: a domain name that points to the server's public IP address. Open TCP ports 80 and 443 on the server firewall. Caddy uses them.
- For **tunnel** mode: a Cloudflare account and a tunnel token. No ports open on the machine.
- Network access while the app image builds and pulls packages. The setup prints this hint when the build fails.

## 2. Install on Windows

Run `TimeWillBill-Setup-0.1.0.exe` as administrator. The build reads `product.json` for the name, version, publisher and default port, and compiles those values into setup. Setup does not ask for an install folder. It installs to `C:\Program Files\Time Will Bill`.

### 2.1 What setup does

Setup picks one of three modes at startup:

| Mode | When | What it does |
| --- | --- | --- |
| New | No finished first setup: no valid `settings.json`, no `setup_done` true, or no `timewillbill.db` | Secures the data folder. Asks for the first sign-in and business details. Copies files. Runs migrations. Creates the first admin. Installs and starts the service. |
| Update | `settings.json`, `timewillbill.db` and `program\server.py` exist | Stops the service. Saves the old folders. Copies the new files. Updates the database. Starts the service again. |
| Reattach | `settings.json` and `timewillbill.db` exist, but `program\server.py` is missing | Skips the questions. Installs the program files. Updates the database. Starts the service. |

In New mode, setup asks for:

- Your name. Use letters, numbers, dot or dash. No spaces.
- Password, at least 8 characters, typed twice.
- Company name.
- Currency. Use 3 letters, for example USD.
- Who can use it: "Only this computer" (default) or "Everyone on our office network".

The second choice shows this warning: "The office network link is not encrypted. Use it only on a network you trust."

In New mode, setup also:

1. Sets the owner of the data folder to Administrators. It removes inherited permissions. It grants full control to SYSTEM and Administrators, and modify to LocalService.
2. Copies the files.
3. Runs `server.py setup --answers <file>`, which creates `settings.json`, makes the two upload links, runs database migrations, creates the first admin with a password, and writes `setup_done`.
4. Writes the service file and installs the Windows service.
5. Adds the firewall rule when the network choice is on.
6. Starts the service and waits up to 90 seconds for `/_ready`.
7. Makes a Start menu link and a desktop link to `http://localhost:<port>`.

Setup stops if the data folder is a junction (a folder link) or is owned by another account. A new setup secures the data folder before it copies files. If an update fails or is cancelled during the copy, setup puts the old folders back and starts the old service. A power loss during an update also rolls back on the next run.

### 2.2 Files and folders

Program folder: `C:\Program Files\Time Will Bill`

| Item | What it is |
| --- | --- |
| `program\` | The app, `server.py`, `product.json`, `migrations`, `translations` and licenses |
| `python\` | The standalone Python 3.11 runtime and installed packages |
| `service\TimeWillBill.exe` | WinSW 2.12.0, the service helper |
| `service\TimeWillBill.xml` | The service definition, written by setup |
| `pango\` | PDF DLLs for WeasyPrint. Left out when building with `--no-pango` |
| `THIRD-PARTY-NOTICES` | Notices for WinSW, Python and the Pango packages |
| `program.previous\` | The old program folder during an update |
| `python.previous\` | The old Python folder during an update |

Data folder: `C:\ProgramData\Time Will Bill`

| Item | What it is |
| --- | --- |
| `timewillbill.db` | The SQLite database |
| `settings.json` | Secret keys, port, network choice and setup state |
| `installation.json` | Setup complete flag and telemetry consent fields |
| `uploads\` | Uploaded files such as receipts and avatars |
| `files\` | Target of the junction `program\uploads` |
| `static_uploads\` | Target of the junction `program\app\static\uploads` (logos and uploaded pages) |
| `backups\` | Automatic and manual backups, before-update database copies, and `settings-copy.json` |
| `logs\` | App log, JSON log, setup log and service log |
| `timewillbill.unfinished-<time>.db` | An old database moved aside when the first setup did not finish |

Two junctions point the app back to the data folder:

- `program\uploads` -> `C:\ProgramData\Time Will Bill\files`
- `program\app\static\uploads` -> `C:\ProgramData\Time Will Bill\static_uploads`

After the first setup finishes, setup writes a copy of `settings.json` to `backups\settings-copy.json`.

### 2.3 Service

The service name is `TimeWillBill`. The display name is Time Will Bill. Setup writes `service\TimeWillBill.xml` and installs it with WinSW.

| Property | Value |
| --- | --- |
| Executable | `%BASE%\..\python\python.exe` |
| Arguments | `-X utf8 "%BASE%\..\program\server.py" run` |
| Working folder | `%BASE%\..\program` |
| Account | `NT AUTHORITY\LocalService` |
| Start mode | Automatic |
| Stop timeout | 15 seconds |
| Restart on failure | Restart after 10 seconds, then 30 seconds, then 60 seconds |
| Service log | `C:\ProgramData\Time Will Bill\logs`, roll by size, 10240 KB threshold, keep 5 files |

`server.py run` starts the app with gevent and Flask-SocketIO. It listens on `127.0.0.1` when the network choice is off, or on `0.0.0.0` when it is on.

### 2.4 Port and firewall

The port is saved in `settings.json`. New installs start at the default port 8080 and try 20 ports (8080 to 8099). Setup tests each port on 127.0.0.1 and 0.0.0.0, and on IPv6 too when IPv6 is available. Setup stops with "No free port was found from 8080 to 8099." when all 20 ports are busy.

The firewall rule name is `Time Will Bill`. Setup adds it only when the network choice is on. The rule allows inbound TCP on the app port from `LocalSubnet` only. Setup removes the old rule and adds it again on each update. Uninstall removes it.

The local link is `http://localhost:<port>`. The network link is `http://<computer name>:<port>`.

### 2.5 Silent install with an answers file

Use `/VERYSILENT` with `/ANSWERS=<file>`:

```
TimeWillBill-Setup-0.1.0.exe /VERYSILENT /ANSWERS=C:\path\answers.json
```

The answers file is JSON with five keys:

```json
{
  "username": "admin",
  "password": "change-this-password",
  "company_name": "Example Office",
  "currency": "USD",
  "network": false
}
```

| Key | Rule |
| --- | --- |
| `username` | Letters, numbers, dot or dash. No spaces. Saved in lowercase |
| `password` | At least 8 characters |
| `company_name` | Not empty |
| `currency` | 3 letters |
| `network` | `true` for the office network, `false` for only this computer |

Setup deletes the answers file when first setup ends. If you run silent setup without `/ANSWERS`, setup shows: "Use /ANSWERS=<file> with /VERYSILENT." Setup exit code is 0 on success and 1 on failure.

### 2.6 Signing

Fork Commons signs the setup file after the build, with an Azure code-signing certificate. Windows then shows the name of the publisher when you start it. Right-click the file, choose Properties, then Digital Signatures, to look at it. A setup file that you build yourself is not signed, and Windows shows a warning for it. `setup.iss` also has an optional block (`#ifdef Signed`) for a sign tool of your own; `build.py` does not use it.

## 3. Install on Linux

Run the commands in the `docker/server` folder. The scripts also work when you call them by full path from another folder. If the scripts are not executable, run `chmod +x setup.sh update.sh backup.sh restore.sh` once.

### 3.1 What setup.sh does

1. Checks Docker and Docker Compose v2.
2. Asks the questions, or takes the answers from flags or environment variables.
3. Makes private keys and writes `.env` with mode 600.
4. Builds the app image from the repository `Dockerfile`.
5. Starts the database (`postgres:16-alpine`) and waits until it is healthy.
6. Runs the `init-data` step to create the data folders with owner 1000:1000.
7. Runs database migrations and creates the first admin with `flask first-setup` from a temporary JSON file. The admin details reach the container on standard input, not on the command line. The file is deleted after use.
8. Starts the app and Caddy (public) or cloudflared (tunnel), and waits until both are healthy.
9. Writes `.env.setup-complete`.

Other marker files in `docker/server`:

- `.env.admin-created` records the admin name, or `admin=existing` when an admin already existed.
- `.env.tunnel-token-retry` makes a failed tunnel-token run ask for the token again.

If setup fails partway, fix the problem and run `./setup.sh` again. It keeps the existing `.env` and continues. If the first admin was made, setup does not ask for it again. When `.env` and `.env.setup-complete` both exist, `./setup.sh` exits and tells you to use `./update.sh`, `./backup.sh` or `./restore.sh`.

### 3.2 Every option of setup.sh

Run `./setup.sh --help` to print this list.

| Option | What it sets | Default |
| --- | --- | --- |
| `--site-address HOST` | Public web host name, for example `time.example.com` | Asked, or `SITE_ADDRESS` |
| `--mode` | How people reach the server: public or tunnel | Asked, or `SETUP_MODE` |
| `--company-name NAME` | Company name, 1 to 200 characters | Asked, or `COMPANY_NAME` |
| `--timezone ZONE` | Time zone, for example `America/New_York` | Machine time zone, or `TIMEZONE` |
| `--currency CODE` | 3-letter currency code | `USD`, or `CURRENCY` |
| `--admin-username NAME` | First admin name, 1 to 100 letters, numbers, dots, dashes or underscores | `admin`, or `ADMIN_USERNAME` |
| `--password-file FILE` | Read the admin password from a file | `ADMIN_PASSWORD_FILE` |
| `--tunnel-token-file FILE` | Read the Cloudflare tunnel token from a file | `TUNNEL_TOKEN_FILE` |
| `--caddy-tls internal` | Use Caddy's internal certificate for tests or a private network | Empty, or `CADDY_TLS` |
| `-h`, `--help` | Show help | |

Environment variables also accepted: `SITE_ADDRESS`, `SETUP_MODE`, `COMPANY_NAME`, `TIMEZONE`, `CURRENCY`, `ADMIN_USERNAME`, `ADMIN_PASSWORD`, `ADMIN_PASSWORD_FILE`, `TUNNEL_TOKEN`, `TUNNEL_TOKEN_FILE`, `CADDY_TLS`, `HTTP_PORT`, `HTTPS_PORT`.

Passwords and tunnel tokens are never accepted as command-line values. The script stops with an error if you pass `--password`, `--admin-password`, `--token` or `--tunnel-token`.

Validation rules read from `setup.sh`:

- The site address is a plain host name. The script strips `https://`, `http://` and a trailing `/`. It rejects a port, a path or bad labels.
- The time zone must exist under `/usr/share/zoneinfo`.
- The currency is 3 letters. The admin name is lowercased and must match `[a-z0-9._-]{1,100}`. The password is at least 8 characters and not only spaces.
- `HTTP_PORT` and `HTTPS_PORT` are numbers from 1 to 65535. The defaults are 80 and 443.
- `CADDY_TLS` is empty or `internal`.
- The tunnel token uses only `A-Z a-z 0-9 . _ ~ + / = -`.

### 3.3 Public mode

1. Point the domain name at the server's public IP address. Open TCP ports 80 and 443.
2. Run `./setup.sh` and choose `public`.
3. Caddy listens on ports 80 and 443 and gets the certificate by itself. Do not install a separate certificate.
4. Open `https://<site address>` and sign in with the admin name and password.

For a test or a private network, set `CADDY_TLS=internal` or pass `--caddy-tls internal`. Caddy then uses its own certificate. `HTTP_PORT` and `HTTPS_PORT` change the published host ports.

### 3.4 Tunnel mode

1. In Cloudflare, go to Zero Trust > Networks > Tunnels. Create a tunnel, choose Cloudflared, and copy the token.
2. Add a public hostname, for example `time.example.com`. Choose service type HTTP and enter `app:8080` as the URL.
3. On the office Linux machine, run `./setup.sh` and choose `tunnel`. Paste the token when asked. The input is hidden.
4. Wait for setup to finish, then open the Cloudflare hostname and sign in.

Cloudflare reaches the app at `http://app:8080` inside the Docker network. No ports open on the office machine. If the tunnel token is wrong, setup fails only after it sees that the app itself is healthy. A new run asks for the token again and keeps your other settings.

### 3.5 Containers and volumes

`compose.yml` defines these services:

| Service | Image | Notes |
| --- | --- | --- |
| `db` | `postgres:16-alpine` | Internal network only. No host port |
| `app` | Built from the repository `Dockerfile` | Health check on `http://localhost:8080/_ready` |
| `init-data` | Same app image | One-shot run that makes and chowns the data folders |
| `caddy` | `caddy:2-alpine` | Profile `public`. Publishes `HTTP_PORT` and `HTTPS_PORT` |
| `cloudflared` | `cloudflare/cloudflared:2025.6.1` | Profile `tunnel`. Runs the tunnel with `TUNNEL_TOKEN` |

Volumes: `app_data` at `/data`, `app_files` at `/app/uploads`, `app_static_uploads` at `/app/app/static/uploads`, `app_logs` at `/app/logs`, `db_data` at `/var/lib/postgresql/data`, `caddy_data` at `/data`, `caddy_config` at `/config`.

Compose prefixes volume and container names with the project name. `setup.sh` writes `PROJECT_NAME=time-will-bill`.

`UPLOAD_FOLDER` is `/data/uploads`, so uploads live inside the `app_data` volume. The app writes logs to `/app/logs/timetracker.log` inside the `app_logs` volume.

## 4. Settings that matter

Most business settings live in the database and are edited in the app. The Admin pages are `/admin/settings`, `/admin/modules`, `/admin/users`, `/admin/api-tokens`, `/admin/backups` and `/admin/email`.

### 4.1 Linux `.env`

`setup.sh` writes this file in `docker/server` with mode 600. It holds private keys.

| Name | What it does | Default |
| --- | --- | --- |
| `PROJECT_NAME` | Docker Compose project name and volume name prefix | `time-will-bill` |
| `COMPOSE_PROFILES` | The setup mode. Selects the `caddy` or `cloudflared` profile | `public` or `tunnel` (asked) |
| `SITE_ADDRESS` | Public host name. Used by Caddy, `APP_BASE_URL` and CSRF trusted origins | Asked, required |
| `CADDY_TLS` | Caddy TLS mode. Empty means the public certificate; `internal` means Caddy's own certificate | Empty |
| `HTTP_PORT` | Host port published for Caddy's port 80 | `80` |
| `HTTPS_PORT` | Host port published for Caddy's port 443 | `443` |
| `TZ` | Time zone for the app and database | Machine time zone |
| `CURRENCY` | Default currency | `USD` |
| `POSTGRES_DB` | Database name | `timetracker` |
| `POSTGRES_USER` | Database user | `timetracker` |
| `POSTGRES_PASSWORD` | Database password, generated as 48 hex characters | Generated |
| `SECRET_KEY` | Signs sessions and CSRF data. Also the API token hash pepper fallback | Generated, 64 hex characters |
| `METRICS_TOKEN` | Token for `/metrics`. Send it in `X-Metrics-Token` or as the `token` query argument | Generated, 64 hex characters |
| `SETTINGS_ENCRYPTION_KEY` | Fernet key that encrypts secret settings fields such as the mail password | Generated, 44 characters |
| `TUNNEL_TOKEN` | Cloudflare tunnel token | Empty in public mode; asked in tunnel mode |

Keep `.env` private. Backups made by `backup.sh` contain a copy of it, so keep those private too.

### 4.2 Windows `settings.json`

The file is `C:\ProgramData\Time Will Bill\settings.json`. Setup reads `SECRET_KEY`, `SETTINGS_ENCRYPTION_KEY`, `port`, `network` and `setup_done`.

| Name | What it does | Default |
| --- | --- | --- |
| `SECRET_KEY` | Signs sessions and CSRF data. Also the API token hash pepper fallback | Generated with `secrets.token_urlsafe(48)` |
| `SETTINGS_ENCRYPTION_KEY` | Fernet key that encrypts secret settings fields | Generated from 32 random bytes |
| `port` | TCP port the app listens on | First free port from 8080 to 8099 |
| `network` | `false` listens on 127.0.0.1 and adds no firewall rule. `true` listens on 0.0.0.0 and adds the firewall rule | `false` |
| `setup_done` | `true` after the first setup finished. Used to pick New, Update or Reattach | Not present until first setup finishes |

If `settings.json` is missing or damaged, setup stops and tells you to put back the copy in `backups\settings-copy.json`.

### 4.3 App environment variables

Both installers set these variables for the app. On Linux, `compose.yml` passes a fixed list to the `app` service. To add another app variable there, add it to the `app` environment in `docker/server/compose.yml`. On Windows, `server.py` copies the service process environment with `os.environ`, so set extra variables as computer environment variables and restart the service.

| Name | What it does | Default in the installed setups |
| --- | --- | --- |
| `DATABASE_URL` | Database connection string | SQLite URL for `timewillbill.db` on Windows; PostgreSQL URL on Linux |
| `DATA_DIR` | Data folder used for installation config and default upload path | `C:\ProgramData\Time Will Bill` on Windows; `/data` on Linux |
| `UPLOAD_FOLDER` | Upload folder | `C:\ProgramData\Time Will Bill\uploads` on Windows; `/data/uploads` on Linux |
| `BACKUP_FOLDER` | Folder for in-app backup archives | `C:\ProgramData\Time Will Bill\backups` on Windows; unset on Linux, so it falls back to `<UPLOAD_FOLDER>/backups` |
| `LOG_FILE` | App log file | `C:\ProgramData\Time Will Bill\logs\timetracker.log` on Windows; `/app/logs/timetracker.log` on Linux |
| `LOG_LEVEL` | Log level | `INFO` |
| `APP_BASE_URL` | Base URL for links in e-mail and pages | `http://<computer name>:<port>` on Windows; `https://<site address>` on Linux |
| `ENABLE_TELEMETRY` | Turns telemetry on or off. An explicit value wins over the Admin setting | `false` on both |
| `VERSION_CHECK_GITHUB_REPO` | GitHub repository for the update check. Empty turns the check off | Empty on both |
| `SUPPORT_UI_ENABLED` | Shows the original project's money and support pages | `false` (app default) |
| `ALLOW_SELF_REGISTER` | Lets people make their own account | `false` on both |
| `CREATE_DEFAULT_ADMIN` | Lets startup make a default admin account | `false` on both |
| `AUTH_METHOD` | Sign-in method: `none`, `local`, `oidc`, `ldap`, `saml`, `both` or `all` | `local` |
| `SCHEDULER_ENABLED` | Runs the background scheduler inside the app | `true` |
| `REDIS_ENABLED` | Uses Redis for cache and rate limits | `false` on both (the app default is `true`) |
| `MAIL_SERVER`, `MAIL_PORT`, `MAIL_USE_TLS`, `MAIL_USE_SSL`, `MAIL_USERNAME`, `MAIL_PASSWORD`, `MAIL_DEFAULT_SENDER` | SMTP fallback when the database mail setting is off | `localhost`, `587`, `true`, `false`, unset, unset, `noreply@timetracker.local` |
| `SETTINGS_ENCRYPTION_KEY` | Encrypts secret settings fields | From `.env` or `settings.json` |

The Linux setup also sets `SESSION_COOKIE_SECURE`, `REMEMBER_COOKIE_SECURE`, `CSRF_COOKIE_SECURE` and `WTF_CSRF_SSL_STRICT` to true, `PREFERRED_URL_SCHEME` to `https`, and `LOGIN_RATE_LIMIT` to `20 per minute`. The Windows setup sets the cookie and CSRF flags to false and the URL scheme to `http`, because it serves plain HTTP.

## 5. Update

### Windows

Run the new setup file. Do not uninstall the old version first.

Setup sees the settings file, database and `program\server.py`, so it picks Update mode:

1. It stops the service (up to 60 seconds).
2. It removes the two upload junctions.
3. It writes `C:\ProgramData\Time Will Bill\update-in-progress.txt` with the name of the newest existing before-update backup.
4. It renames `program` to `program.previous` and `python` to `python.previous`.
5. It copies the new files.
6. At the end of the copy it runs `server.py upgrade`. That command makes the junctions again, copies the SQLite database to `backups\before-update-<timestamp>.db`, and runs database migrations. If a migration fails, it puts the database copy back.
7. It writes the service file, removes the old firewall rule, adds it again when the network choice is on, and starts the service.
8. It waits up to 90 seconds for `/_ready`.
9. On success it deletes the `.previous` folders and the update marker.

On failure, or if you cancel during the copy, setup stops the new service, deletes the new folders, renames the `.previous` folders back, restores the newest database copy, remakes the junctions and starts the old service. If power is lost mid-update, the next setup run sees the `.previous` folders or the marker and rolls back first.

The setup rewrites the Start menu and desktop links after install and update. Read the log at `C:\ProgramData\Time Will Bill\logs\setup.log` if setup does not finish.

### Linux

Run `./update.sh` in `docker/server`.

1. It runs `./backup.sh` first. If the backup fails, it stops and changes nothing.
2. It builds the app image again with `docker compose build app`.
3. It restarts the app and the edge service: `caddy` in public mode, `cloudflared` in tunnel mode, and waits for them.
4. On success it prints "Update complete." and the site address.

On failure it prints the step that failed, the backup path, the command to go back, and the log command `docker compose logs app`. To go back, put the previous app code back in the folder, then run `./restore.sh --yes <backup-file>`.

Database migrations run when the app container starts. `start.py` runs Alembic `upgrade(revision="heads")` in migrate mode before it starts gunicorn.

## 6. Backup and restore

### Windows

Two kinds of backup exist:

**In-app backup.** The background job `scheduled_backup` makes a zip file each day at the time in `backup_time` (default `02:00`). It keeps files for `backup_retention_days` (default 30) days. The archive name is `timewillbill_backup_<timestamp>.zip` and it is in `C:\ProgramData\Time Will Bill\backups`. Admin > Backups at `/admin/backups` makes a backup on demand, downloads it, deletes it and restores one. Restore at `/admin/restore` accepts an existing backup or an uploaded zip, restores the database, puts uploads back and runs migrations to the newest revision.

The zip contains:

- `manifest.json` with creation time, database type and Alembic revision
- `db.sqlite` (SQLite) or `db.dump` (PostgreSQL)
- `settings.json` with the Settings row as text
- `uploads` folder with static upload files
- `data_uploads` folder with the upload folder, without the backups inside it
- `app_uploads` folder with files under the program's uploads folder when it is a different folder

**Copies made by setup.** Before each update, `server.py upgrade` writes `backups\before-update-<timestamp>.db`. It uses SQLite's online backup and waits up to 60 seconds if the database is busy. After the first setup, setup writes `backups\settings-copy.json`.

Restore on Windows:

- From the app: Admin > Backups > Restore, then pick the archive.
- After a failed update: setup does this by itself.
- If first setup fails and the database did not exist before, setup deletes the new database and new `settings.json`, stops and removes the service, removes the firewall rule and removes the upload links.

### Linux

**Server backup.** Run `./backup.sh` in `docker/server`. It makes one `.tar.gz` file in the `backups` folder by default. Set `BACKUP_DIR` to use another folder. The file name is `time-will-bill-YYYYMMDD-HHMMSS.tar.gz` in UTC. The folder mode is 700 and the file mode is 600.

The archive contains:

- `.env`
- `pg_dump.custom`, a custom-format PostgreSQL dump
- `app_data.tar` from `/data`
- `app_files.tar` from `/app/uploads`
- `app_static_uploads.tar` from `/app/app/static/uploads`

Logs are not in this archive. Copy the backup file off the server.

**Restore.** Run `./restore.sh [--yes] [--no-safety-backup] <backup-file.tar.gz>`.

| Option | What it does |
| --- | --- |
| `--yes`, `-y` | Do not ask before replacing data |
| `--no-safety-backup` | Skip the safety backup of current data |
| `-h`, `--help` | Show help |

The restore script:

1. Checks that the file is a valid tar.gz, has no unsafe paths, and contains all five files.
2. Checks the backup `.env` has the required keys and checks the archive and the database dump.
3. Checks free disk space: about twice the backup size in the temp folder, the `docker/server` folder and the Docker root folder.
4. Asks before it replaces data, unless you pass `--yes`.
5. Saves a safety backup with `./backup.sh` when current data exists, unless you pass `--no-safety-backup`.
6. Builds the app image, stops the server, replaces `.env`, starts the database, restores the dump into a new database, and switches to it by renaming the old and new databases.
7. Replaces the three data folders from the archives.
8. Starts the app and the edge service and waits for them to be healthy.

For a new machine: install Docker and the `docker/server` folder, copy the backup file there, and run the same command. If the web address changes, change `SITE_ADDRESS` in `.env` and the DNS or Cloudflare hostname. Then run `docker compose --profile public up -d` or `docker compose --profile tunnel up -d`.

**In-app backup on Linux.** Admin > Backups also works. It runs `pg_dump` inside the app image and writes `timewillbill_backup_<timestamp>.zip` under `<UPLOAD_FOLDER>/backups`, which is `/data/uploads/backups` in the `app_data` volume. This is a different folder from the `backups` folder in `docker/server`.

## 7. Move to another machine

### Windows to a new Windows PC

1. Stop the `TimeWillBill` service on the old PC.
2. Copy `C:\ProgramData\Time Will Bill` to the new PC at the same path.
3. Make sure the copied folder is owned by Administrators or SYSTEM. Setup stops with "The data folder was not made by this setup" when the owner is another account.
4. Run `TimeWillBill-Setup-0.1.0.exe` on the new PC. Setup sees the settings and database but no `program\server.py`, so it picks Reattach mode. It skips the questions, installs the program files, updates the database, installs the service and starts it.
5. Open the local link or the desktop link.

### Linux to a new Linux server

1. On the old server, run `./backup.sh` and copy the `.tar.gz` file to the new server.
2. On the new server, install Docker Engine and the Docker Compose plugin. Copy the `docker/server` folder and the backup file.
3. Run `./restore.sh <backup-file.tar.gz>`. Restore puts back `.env`, the database and the files.
4. If the web address changed, change `SITE_ADDRESS` in `.env` and update DNS or Cloudflare. Then run `docker compose --profile public up -d` or `docker compose --profile tunnel up -d`.

## 8. E-mail (SMTP)

Open Admin > Email at `/admin/email`. The page saves the settings in the `settings` table. The page calls `/admin/email/configure` to save and `/admin/email/test` to send a test message.

| Setting | What it does | Default |
| --- | --- | --- |
| `mail_enabled` | Uses the database mail settings instead of the environment | `false` |
| `mail_server` | SMTP server host name | Empty |
| `mail_port` | SMTP server port | `587` |
| `mail_use_tls` | Uses STARTTLS | `true` |
| `mail_use_ssl` | Uses SSL | `false` |
| `mail_username` | SMTP user name | Empty |
| `mail_password` | SMTP password. Stored encrypted with `SETTINGS_ENCRYPTION_KEY` when that key is set | Empty |
| `mail_default_sender` | Sender address | Empty |
| `mail_test_recipient` | Address for the test message | Empty |

When `mail_enabled` is true and `mail_server` is set, the database settings win over the environment. Otherwise the app uses `MAIL_SERVER`, `MAIL_PORT`, `MAIL_USE_TLS`, `MAIL_USE_SSL`, `MAIL_USERNAME`, `MAIL_PASSWORD` and `MAIL_DEFAULT_SENDER`. When no server is set, the sender falls back to `noreply@timetracker.local`.

E-mail is used by password reset, client portal links, invoices and the background jobs that send reminders and reports. If mail is off, those messages are not sent.

## 9. Single sign-on (OIDC, LDAP)

Set `AUTH_METHOD` to pick a sign-in method. The values are `none` (no password, trusted environments only), `local` (password, default), `oidc`, `ldap`, `saml`, `both` (OIDC plus local password) and `all` (local, OIDC, LDAP and SAML).

### 9.1 OIDC

OIDC means OpenID Connect, a standard sign-in through another identity provider.

| Setting | What it does | Default |
| --- | --- | --- |
| `OIDC_ISSUER` | Issuer URL, for example a Microsoft tenant URL | Unset |
| `OIDC_CLIENT_ID` | Client ID from the identity provider | Unset |
| `OIDC_CLIENT_SECRET` | Client secret | Unset |
| `OIDC_REDIRECT_URI` | Callback URL. The route is `/auth/oidc/callback` | Built from the request when unset |
| `OIDC_SCOPES` | Requested scopes | `openid profile email` |
| `OIDC_USERNAME_CLAIM` | Claim used as the user name | `preferred_username` |
| `OIDC_FULL_NAME_CLAIM` | Claim used as the full name | `name` |
| `OIDC_EMAIL_CLAIM` | Claim used as the e-mail address | `email` |
| `OIDC_GROUPS_CLAIM` | Claim that holds group names | `groups` |
| `OIDC_ADMIN_GROUP` | Group that makes a user an admin | Unset |
| `OIDC_ADMIN_EMAILS` | Comma-separated e-mail addresses that make a user an admin | Empty |
| `OIDC_ROLE_GROUP_MAP` | JSON map from group name to role name | `{}` |
| `OIDC_ROLE_SYNC_MODE` | `additive` only adds roles. `sync` also removes mapped roles that the groups no longer give | `additive` |
| `OIDC_NEVER_REVOKE_USER_IDS` | Comma-separated user IDs that role sync never removes | Empty |

The login link is `/login/oidc`. The callback is `/auth/oidc/callback`.

### 9.2 LDAP

LDAP means Lightweight Directory Access Protocol, a directory service such as Active Directory or OpenLDAP.

| Setting | What it does | Default |
| --- | --- | --- |
| `LDAP_HOST` | Directory server host | `localhost` |
| `LDAP_PORT` | Directory server port | `389` |
| `LDAP_USE_SSL` | Uses LDAP over SSL | `false` |
| `LDAP_USE_TLS` | Uses STARTTLS | `false` |
| `LDAP_BIND_DN` | Bind account DN | Empty |
| `LDAP_BIND_PASSWORD` | Bind account password | Empty |
| `LDAP_BASE_DN` | Search base DN | `dc=example,dc=com` |
| `LDAP_USER_DN` | User search branch | `ou=users` |
| `LDAP_USER_OBJECT_CLASS` | User object class | `inetOrgPerson` |
| `LDAP_USER_LOGIN_ATTR` | Login attribute | `uid` |
| `LDAP_USER_EMAIL_ATTR` | E-mail attribute | `mail` |
| `LDAP_USER_FNAME_ATTR` | First name attribute | `givenName` |
| `LDAP_USER_LNAME_ATTR` | Last name attribute | `sn` |
| `LDAP_GROUP_DN` | Group search branch | `ou=groups` |
| `LDAP_GROUP_OBJECT_CLASS` | Group object class | `groupOfNames` |
| `LDAP_ADMIN_GROUP` | Group that makes a user an admin | Empty |
| `LDAP_REQUIRED_GROUP` | Group a user must be in to sign in | Empty |
| `LDAP_TLS_CA_CERT_FILE` | CA certificate file for TLS | Empty |
| `LDAP_TIMEOUT` | Timeout in seconds | `10` |

On Linux, add these variables to the `app` environment in `docker/server/compose.yml`. On Windows, set them as computer environment variables for the service. Restart the app or service after a change. The login form uses LDAP when `AUTH_METHOD` is `ldap` or `all`.

## 10. API tokens and the API description

- The API description is at `/api/docs` (Swagger UI). The OpenAPI document is at `/api/openapi.json`. Its title is "Time Will Bill REST API".
- The documented API is under `/api/v1`. It does not use session cookies.
- Make a token in Admin > API Tokens at `/admin/api-tokens`. The token is shown once. The app stores only a hash.
- Token format: `tt_` plus 32 random characters.
- Send the token in `Authorization: Bearer <token>` or in `X-API-Key: <token>`.
- Tokens have scopes. Choose them when you make the token. The owner's scopes limit the scopes a token can get.
- Expiry: on the admin page, enter the number of days, or leave it empty for a token that never expires. Login tokens that the app makes for the desktop, mobile and web extension use `API_TOKEN_DEFAULT_EXPIRY_DAYS` (90 days). The value 0 means no expiry for those login tokens.
- Default rate limits: `API_TOKEN_RATE_LIMIT_PER_MINUTE` is 100 and `API_TOKEN_RATE_LIMIT_PER_HOUR` is 1000.
- `/api/*` outside `/api/v1` is same-origin JSON for the logged-in web page. It can change with the page and is not the integration contract.
- Health check: `/api/v1/health`.

## 11. Logs and health addresses

### Health and metrics addresses

| Address | What it does |
| --- | --- |
| `/_health` | Liveness probe. Answers `{"status": "healthy"}` with status 200. No database access |
| `/_ready` | Readiness probe. Runs `SELECT 1` on the database. Answers 200 with `ready` or 503 with `not_ready` and `db_unreachable` |
| `/api/v1/health` | API health check. Answers `status` and `timestamp` |
| `/metrics` | Prometheus metrics. When `METRICS_TOKEN` is set, send `X-Metrics-Token` or `?token=`. Without the token the answer is 401. When the token is unset, the page is open and the app logs a warning at startup |

The Windows setup waits for `/_ready` on `http://localhost:<port>`. The Docker health check does the same on `http://localhost:8080/_ready`. The setup computes `METRICS_TOKEN` on Windows as SHA-256 of `metrics:<SECRET_KEY>`. The Linux setup writes a random `METRICS_TOKEN` to `.env`.

### Logs

| System | What | Where |
| --- | --- | --- |
| Both | App log. Rotates at 10 MB, keeps 5 files | `LOG_FILE`. Windows: `C:\ProgramData\Time Will Bill\logs\timetracker.log`. Linux: `/app/logs/timetracker.log` |
| Both | JSON log at level INFO, same rotation | `app.jsonl` next to the app log |
| Windows | Setup failure log. Appends the failure message | `C:\ProgramData\Time Will Bill\logs\setup.log` |
| Windows | Service log from WinSW | `C:\ProgramData\Time Will Bill\logs`. Roll by size, 10240 KB, keep 5 |
| Linux | Container output, including gunicorn access log | `docker compose logs app` and `docker compose logs db` |

Log level: `LOG_LEVEL`, default `INFO`.

## 12. Security checklist

1. **Keep the key files private.** `.env` on Linux and `settings.json` on Windows hold `SECRET_KEY` and `SETTINGS_ENCRYPTION_KEY`. `setup.sh` writes `.env` with mode 600. Windows setup sets the data folder owner to Administrators and limits its permissions.
2. **Use HTTPS.** Public mode gets a certificate from Caddy. Tunnel mode uses Cloudflare. The Windows setup serves plain HTTP. The "Everyone on our office network" choice is not encrypted. Choose "Only this computer" (the default) when other people do not need to reach the app.
3. **Limit the firewall.** The Windows rule allows TCP to the app port from `LocalSubnet` only, and only when the network choice is on. On Linux, PostgreSQL is on the internal network `db_internal` and has no host port.
4. **Close open sign-up.** Both installers set `ALLOW_SELF_REGISTER=false` and `CREATE_DEFAULT_ADMIN=false`. The first admin comes from setup, with a password of at least 8 characters.
5. **Limit login attempts.** The login POST is rate limited. `LOGIN_RATE_LIMIT` defaults to `5 per minute` in the app. The Linux setup sets it to `20 per minute`.
6. **Keep cookies secure on HTTPS.** The Linux setup sets `SESSION_COOKIE_SECURE`, `REMEMBER_COOKIE_SECURE`, `CSRF_COOKIE_SECURE` and `WTF_CSRF_SSL_STRICT` to true. The Windows setup sets them to false because it uses HTTP.
7. **Protect `/metrics`.** Both setups set `METRICS_TOKEN`.
8. **Turn off phone-home features.** Both setups set `ENABLE_TELEMETRY=false` and `VERSION_CHECK_GITHUB_REPO=` (empty). `SUPPORT_UI_ENABLED` is false, so the original project's money pages are off.
9. **Use 2FA where needed.** Each user can turn on a time-based one-time code under `/profile/2fa`. The login code page is `/login/2fa`.
10. **Handle API tokens like passwords.** Tokens are shown once, stored hashed, have scopes and can have an expiry date. Login tokens that the app makes for desktop, mobile and web extension default to 90 days.
11. **Keep backups private.** The Linux backup contains `.env` and has mode 600. The Windows backup contains the database and settings. Copy backups off the machine and test a restore.
12. **Update with the built-in backup.** `update.sh` makes a backup before it rebuilds. The Windows setup copies the database before migrations and rolls back on failure.
13. **Passwords and open browsers.** When somebody changes a password, or an admin sets a new one, every other browser of that person is signed out. The first password of a new person is set by the admin, with at least 8 characters.
14. **Use the limited service account.** The Windows service runs as `LocalService`. That account has modify rights on the data folder, not full control.

## 13. Build the setup file and run the tests

### 13.1 Build the Windows setup file

You need Python 3.11, `uv`, Node.js with npm, and Inno Setup 7.1 or newer with `iscc` on PATH. The default build downloads Pango packages. Unpacking those `.tar.zst` files needs Python 3.14 or newer for built-in zstd support.

1. `WINSW_SHA256` in `scripts/windows-installer/build.py` holds the pinned WinSW v2.12.0 SHA-256. The build stops if it is empty.
2. Commit the app changes first. The build uses `git archive HEAD`.
3. Run from the repository root:

```
python scripts/windows-installer/build.py
```

The build copies the app, Python 3.11, and requirements. It builds the frontend. It compiles translations. It downloads WinSW and checks the SHA-256. It downloads the pinned Pango packages from `scripts/windows-installer/pango-packages.json`, checks every SHA-256, and caches them in `build/pango-cache/`. It writes the stage in `build/windows-installer/` and compiles the setup file.

Options:

| Option | What it does |
| --- | --- |
| `--pango DIR` | Use your own Pango DLLs from a folder |
| `--no-pango` | Build without Pango DLLs |
| `--fast` | Use fast compression for test builds |

The output is `build/windows-installer/TimeWillBill-Setup-0.1.0.exe`. The build prints the installer path, size and SHA-256. `product.json` is the one place for name, short name, version, publisher and default port. `build.py` passes those values to Inno Setup as defines.

The stage folder must stay inside the repository and be ignored by Git. The build checks this with `git check-ignore`.

### 13.2 Run the tests

The repository uses pytest. From the repository root:

```
pip install -r requirements.txt -r requirements-test.txt
pytest
```

`pytest` reads `pytest.ini` and runs the tests in `tests/`. `make test` runs `pytest -v`. `make dev` installs the requirements and the test requirements.

The Windows installer tests load `build.py` and `server.py` directly. Run them alone with:

```
python -m pytest tests/test_windows_installer_files.py -q --no-cov
```

Related test files are `tests/test_first_setup.py`, `tests/test_setup_shared_fixes.py` and `tests/test_installation_config.py`. The tests that make PDF files from HTML need the Pango libraries on the computer.

## 14. Problems and fixes

These messages and fixes come from the setup scripts and the app code.

| Problem | What you see | Fix |
| --- | --- | --- |
| Windows setup refuses the data folder | "The data folder was not made by this setup. Move it or delete it, then run setup again." | Make the folder owner Administrators or SYSTEM, or move the folder away. Then run setup again |
| Windows settings file is missing or damaged | "The settings file is missing" or "The settings file is damaged" | Put back `C:\ProgramData\Time Will Bill\backups\settings-copy.json` as `settings.json`. Then run setup again |
| Silent Windows setup has no answers | "Use /ANSWERS=<file> with /VERYSILENT." | Pass `/ANSWERS=C:\path\answers.json` with `/VERYSILENT`. Check the file exists |
| No free port on Windows | "No free port was found from 8080 to 8099." | Stop the program that holds the port, or free a port in that range. Then run setup again |
| Windows service does not stop | "The service could not be stopped. Log: C:\ProgramData\Time Will Bill\logs\setup.log" | Check the log. Stop the `TimeWillBill` service by hand, then run setup again |
| Windows app does not start | "The app did not start." | Check `logs\setup.log` and `logs\timetracker.log`. Setup waits up to 90 seconds for `/_ready` |
| Windows database update fails | "The database update failed." | Setup rolled back the old folders and database. Check `logs\setup.log`. Fix the cause and run setup again |
| Windows database is busy | "The database is busy. Try again later." | Another program holds `timewillbill.db`. Stop it, then try again. The copy waits 60 seconds |
| Windows update stopped by power loss or cancel | Setup stopped during the copy | Run setup again. It sees `program.previous`, `python.previous` or `update-in-progress.txt` and rolls back first |
| Windows first setup fails | "First setup failed." | Setup removes the new database and settings, the service, the firewall rule and the links. Fix the problem and run setup again |
| Linux Docker Compose is missing or old | "Docker Compose v2 is not available." | Install the Docker Compose plugin, then run the script again |
| Linux setup stopped partway | Setup failed at a named step | Fix the problem and run `./setup.sh` again. It keeps `.env`. If the admin was made, setup does not ask again |
| Linux tunnel token is wrong | Setup fails at "Start the app and cloudflared" | Run `./setup.sh` again. It asks for the token again and keeps your other settings |
| Linux server is already set up | "This server is already set up." | Use `./update.sh`, `./backup.sh` or `./restore.sh` |
| Linux backup fails | "The database is not running. Start the server first, then try again." | Start the server. The `db` container must be running |
| Linux update fails | "Update failed at: <step>" plus the backup path | Read the step and backup path. Check `docker compose logs app`. Restore with `./restore.sh --yes <backup-file>` after putting the old code back |
| Linux restore says the backup is bad | Missing file, unsafe paths, damaged files or damaged database backup | Use a complete backup made by `./backup.sh`. Do not edit the archive |
| Linux restore has no space | "Not enough free disk space in <folder>" | Free about twice the backup size in the named folder, then run restore again |
| Linux restore cannot make a safety backup | Current data exists but `.env` is missing | Put back `.env`, or pass `--no-safety-backup` |
| Readiness check fails | `/_ready` answers 503 with `db_unreachable` | Check the database: `docker compose logs db` on Linux, or `logs\timetracker.log` on Windows |

## 15. Uninstall

### Windows

Open Settings > Apps, find Time Will Bill, and choose Uninstall. Setup runs these uninstall steps:

1. Removes the upload links.
2. Stops the `TimeWillBill` service and uninstalls it.
3. Deletes the firewall rule `Time Will Bill`.
4. Removes `program`, `python`, the `.previous` folders, `service`, `pango`, the Start menu link, the desktop link and an empty app folder.

If the uninstaller cannot remove a link, the service or the firewall rule, it stops and shows an error with the log path.

Your data stays in `C:\ProgramData\Time Will Bill`. The uninstaller shows this message: "Your data was kept in: C:\ProgramData\Time Will Bill". To remove the data too, delete that folder after the uninstall.

### Linux

Run these commands in `docker/server`.

Stop the containers but keep all data and `.env`:

```
docker compose --profile public --profile tunnel down
```

Also delete the saved data (cannot be undone):

```
docker compose --profile public --profile tunnel down -v
```

Delete the `backups` folder yourself if you also want to remove the backup files. Without `-v`, the data volumes stay.
