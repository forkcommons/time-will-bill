# Time Will Bill on a rented Linux server (Caddy, automatic https)

Use this guide for a server with a public web address and a domain name that points at the server's IP address.
Caddy gets and renews the https certificate by itself. Do not make a certificate by hand.

You need a Linux server (Debian, Ubuntu, Fedora or a sibling), root or sudo, and a domain name such as `time.example.com`.
The setup script asks questions and writes the files. Do not edit the files by hand.

## 1. Install Time Will Bill

Use the file for the computer's processor (most servers: `amd64`; ARM servers: `arm64`).

Debian or Ubuntu:

```bash
sudo apt install ./TimeWillBill-0.1.1-linux-amd64.deb
```

Fedora or another rpm system:

```bash
sudo dnf install ./TimeWillBill-0.1.1-linux-amd64.rpm
```

Or unpack the `.tar.gz` and run its script:

```bash
tar xzf TimeWillBill-0.1.1-linux-amd64.tar.gz
cd TimeWillBill-0.1.1-linux-amd64
sudo ./install.sh
```

The service starts now and starts again at every boot.
Its data is in `/var/lib/twb`. It runs as the user `twb` with limits. It listens only on `127.0.0.1:8088`, and trusts `127.0.0.1` as its proxy.

## 2. Install Caddy

Install Caddy from the official page for your system: <https://caddyserver.com/docs/install>.
On Debian and Ubuntu, `sudo apt install -y caddy` often works. On other systems, use the Caddy package for that system.
Check it:

```bash
caddy version
```

## 3. Point the domain name at the server

At your domain name provider, make an `A` record (and an `AAAA` record if the server has IPv6) for `time.example.com` that points to the server's IP address.
At your server provider, open TCP ports `80` and `443`. Caddy needs both to get the certificate.

## 4. Run the question script

```bash
sudo twb-configure
```

Answer:
1. `1` for a rented server.
2. The public web address, for example `time.example.com`.

The script writes `/etc/caddy/twb.caddy` and adds one import line for it to `/etc/caddy/Caddyfile`, so other sites on the same server stay.
It checks the result with `caddy validate`, and restarts Caddy.
If an old Caddyfile was there, the script saves a copy next to it with `.bak.` and the time in its name.

## 5. Finish setup in the browser

Open `https://time.example.com` in a browser.
The first page makes the first sign-in (the admin) and the business name.
If the browser shows only the sign-in page, or the program asks for a setup code, get the one-time setup link on this computer (as the service user `twb`):

```bash
sudo -u twb twb setup-link --data /var/lib/twb
```

Open that link in the browser. The code is behind the `#`, so it is not sent to the server as a path.

## Good to know

- **Update:** install the newer `.deb`, `.rpm` or `.tar.gz` the same way. The service stops, the files change, the service starts again, and the data stays in `/var/lib/twb`.
- **Data:** everything is in `/var/lib/twb`. Copy that folder to make a backup.
- **Remove:** `sudo apt remove twb` or `sudo dnf remove twb` or `sudo ./install.sh --uninstall`. The program is removed and the data in `/var/lib/twb` is kept.
- **Logs:** `journalctl -u twb -n 50 --no-pager` and `journalctl -u caddy -n 50 --no-pager`.
- **The script again:** run `sudo twb-configure` again if the web address changes. It replaces its own files safely.
