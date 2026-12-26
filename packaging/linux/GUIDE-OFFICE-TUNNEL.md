# Time Will Bill on an office Linux computer (Cloudflare tunnel)

Use this guide for a computer in the office. People reach it through a Cloudflare tunnel.
No port is opened on the office router or on the computer. Cloudflare gives the https connection.

You need a Linux computer, root or sudo, a free Cloudflare account, and a domain name in Cloudflare such as `example.com`.
The setup script asks questions and writes the files. Do not edit the files by hand.

## 1. Install Time Will Bill

Use the file for the computer's processor (`amd64` or `arm64`).

Debian or Ubuntu:

```bash
sudo apt install ./TimeWillBill-0.1.0-linux-amd64.deb
```

Fedora or another rpm system:

```bash
sudo dnf install ./TimeWillBill-0.1.0-linux-amd64.rpm
```

Or unpack the `.tar.gz` and run its script:

```bash
tar xzf TimeWillBill-0.1.0-linux-amd64.tar.gz
cd TimeWillBill-0.1.0-linux-amd64
sudo ./install.sh
```

The service starts now and starts again at every boot.
Its data is in `/var/lib/twb`. It runs as the user `twb` with limits. It listens only on `127.0.0.1:8088`, and trusts `127.0.0.1` as its proxy, so a stranger's wrong passwords do not lock out people in the office.

## 2. Install cloudflared

Install `cloudflared` from the official page for your system:
<https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/>

Check it:

```bash
cloudflared --version
```

## 3. Make the tunnel in Cloudflare

1. Open Cloudflare, then **Zero Trust > Networks > Tunnels**.
2. Click **Create a tunnel** and choose **Cloudflared**. Give it a name, for example `time-will-bill`.
3. Cloudflare shows a token. Keep the page open. You will paste this token in step 4.
4. Add a **Public hostname**, for example `time.example.com`.
   Choose service type **HTTP** and URL `127.0.0.1:8088`. Save it.

The computer with `cloudflared` connects out to Cloudflare. Nothing connects in from the internet.

## 4. Run the question script

```bash
sudo twb-configure
```

Answer:
1. `2` for an office computer with a Cloudflare tunnel.
2. The public web address, for example `time.example.com`.
3. The tunnel token. The typing is hidden. Nothing is printed.

The script writes `/etc/cloudflared/token.env` (only root can read it) and `/etc/systemd/system/cloudflared.service`, then starts the tunnel.
If you want to use a token file, use `sudo twb-configure --mode tunnel --address time.example.com --token-file /root/token` and delete your file after.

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
- **Remove:** `sudo apt remove twb` or `sudo dnf remove twb` or `sudo ./install.sh --uninstall`. The program is removed and the data in `/var/lib/twb` is kept. To remove the tunnel too: `sudo systemctl disable --now cloudflared`, then delete `/etc/systemd/system/cloudflared.service` and `/etc/cloudflared/token.env`.
- **Logs:** `journalctl -u twb -n 50 --no-pager` and `journalctl -u cloudflared -n 50 --no-pager`.
- **The script again:** run `sudo twb-configure` again if the web address or token changes. It replaces its own files safely.
