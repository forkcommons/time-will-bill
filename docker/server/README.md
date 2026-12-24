# Time and Billing on a Linux server

This folder runs Time and Billing in one of two ways:

- **public**: a rented server. Caddy gets and renews the HTTPS certificate. Ports 80 and 443 are used.
- **tunnel**: an office Linux machine behind a Cloudflare tunnel. No ports are opened on the machine.

You need Docker Engine and the Docker Compose plugin (v2). Run the commands below in this folder (`docker/server`). The scripts also work if you call them by full path from another folder. If the scripts are not executable on your machine, run `chmod +x setup.sh update.sh backup.sh restore.sh` once.

The first run creates `.env` with private keys. Keep it private. Backups contain a copy of `.env`, so keep them private too.

## Public server

1. Point the domain name (for example `time.example.com`) at the server's public IP address. Open ports 80 and 443 on the server firewall.
2. Run `./setup.sh`.
3. Answer the questions:
   - Web address: for example `time.example.com`
   - Way: `public`
   - Company name
   - Time zone (press Enter to use the machine's time zone)
   - Currency (press Enter for USD)
   - Admin name (press Enter for `admin`)
   - Admin password (typed twice, hidden)
4. Wait while the app image builds and the database starts. Setup runs migrations and creates the first admin before the site is reachable.
5. When setup finishes, open the web address and sign in with the admin name and password.
6. Run `./backup.sh` and store the backup file somewhere safe.

Caddy gets the certificate by itself. Do not install a separate certificate.

## Tunnel (office machine)

1. In Cloudflare, go to **Zero Trust > Networks > Tunnels**. Click **Create a tunnel**, choose **Cloudflared**, and copy the token.
2. Add a public hostname (for example `time.example.com`). Choose service type **HTTP** and enter `app:8080` as the URL. Save it.
3. On the office Linux machine, run `./setup.sh`.
4. Answer the questions:
   - Web address: the public hostname from Cloudflare
   - Way: `tunnel`
   - Tunnel token (hidden input; paste it and press Enter)
   - Company name
   - Time zone (press Enter to use the machine's time zone)
   - Currency (press Enter for USD)
   - Admin name (press Enter for `admin`)
   - Admin password (typed twice, hidden)
5. Wait for setup to finish, then open the Cloudflare hostname and sign in.
6. Run `./backup.sh` and store the backup file somewhere safe.

No ports are opened on the office machine. The Cloudflare public hostname points to `http://app:8080` inside Docker.

## Update

Run `./update.sh`.

It saves a backup first, rebuilds the app, restarts it, and waits for it to be healthy. If something fails, it prints which step failed, where the backup is, and how to go back. To go back, put the previous app code back in this folder, then run `./restore.sh --yes <backup-file>`.

## Backup

Run `./backup.sh`.

The backup is one `.tar.gz` file in `backups/`. It contains the database dump, uploaded files, app data, and a copy of `.env`. The file is mode 600. Copy it off the server. Set `BACKUP_DIR` to use a different folder.

## Restore

The restore script checks the backup, asks first, and saves a safety backup before stopping the server.

- Same machine: `./restore.sh backups/time-and-billing-YYYYMMDD-HHMMSS.tar.gz`
- New machine: install Docker and this folder, copy the backup file there, then run the same command.
- It asks before replacing data. Use `--yes` for automation: `./restore.sh --yes <backup-file>`.
- First it checks the backup files and free space, and saves a safety backup of the current data with `./backup.sh`. Use `--no-safety-backup` to skip that backup.
- It restores the database into a new database, then switches to it by rename. It replaces files only after that works.
- It replaces `.env`, then starts the server and waits for it to be healthy.
- If the new machine has a different web address, change `SITE_ADDRESS` in `.env` (and update DNS or Cloudflare), then restart with `docker compose --profile public up -d` or `docker compose --profile tunnel up -d`.

## Remove

Stop the containers but keep all data and `.env`:

```bash
docker compose --profile public --profile tunnel down
```

To also delete the saved data (this cannot be undone), add `-v`:

```bash
docker compose --profile public --profile tunnel down -v
```

Then delete `backups/` if you want to remove backups too. Without `-v`, the data stays.

## Automation and private networks

Run `./setup.sh --help` for flags. Every answer can also come from env vars:

- `SITE_ADDRESS`, `SETUP_MODE` (`public` or `tunnel`), `COMPANY_NAME`, `TIMEZONE`, `CURRENCY`, `ADMIN_USERNAME`
- `TUNNEL_TOKEN` or `TUNNEL_TOKEN_FILE`
- `ADMIN_PASSWORD` or `ADMIN_PASSWORD_FILE` (or `--password-file`)

Passwords and tokens are never accepted as command-line values.

For a test or a private network, set `CADDY_TLS=internal` to use Caddy's own certificate. `HTTP_PORT` and `HTTPS_PORT` change the public ports; the defaults are 80 and 443.

If setup fails partway, fix the problem and run `./setup.sh` again. It keeps the existing `.env` and continues safely. If the first admin was already made, setup does not ask for it again, and the admin from your first try is still the one to use.

If the tunnel token is wrong, setup fails instead of saying it is complete. A new run asks for the token again and keeps your other settings.