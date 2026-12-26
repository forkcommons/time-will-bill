#!/usr/bin/env bash
# Guided questions for the two ways to reach Time Will Bill:
#   1. Rented server: Caddy gets the https certificate by itself.
#   2. Office computer: a Cloudflare tunnel, with no open ports.
# The script writes the files; do not edit them by hand.
set -euo pipefail

CADDYFILE="/etc/caddy/Caddyfile"
CF_DIR="/etc/cloudflared"
CF_TOKEN_FILE="$CF_DIR/token.env"
CF_UNIT="/etc/systemd/system/cloudflared.service"
TWB_PORT="8088"

usage() {
  cat <<'EOF'
Set up how people reach Time Will Bill on this computer.

Usage:
  sudo twb-configure
  sudo twb-configure --mode caddy --address HOST
  sudo twb-configure --mode tunnel --address HOST --token-file FILE

Options:
  --mode caddy|tunnel   Rented server with Caddy, or office Cloudflare tunnel
  --address HOST        Public web address, for example time.example.com
  --token-file FILE     File with the Cloudflare tunnel token (tunnel mode)
  -h, --help            Show this text

Without options the script asks questions. A tunnel token is never accepted
as a command-line value.
EOF
}

die() {
  printf 'Error: %s\n' "$*" >&2
  exit 1
}

MODE=""
ADDRESS=""
TOKEN_FILE=""

while [ $# -gt 0 ]; do
  case "$1" in
    --mode) MODE="${2:-}"; shift 2 ;;
    --address) ADDRESS="${2:-}"; shift 2 ;;
    --token-file) TOKEN_FILE="${2:-}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown option: $1" ;;
  esac
done

if [ "$(id -u)" -ne 0 ]; then
  die "run this script with sudo."
fi

if [ ! -x /usr/bin/twb ]; then
  die "Time Will Bill is not installed. Install the package first."
fi
if command -v systemctl >/dev/null 2>&1; then
  if ! systemctl is-active --quiet twb; then
    systemctl start twb >/dev/null 2>&1 || true
  fi
  if ! systemctl is-active --quiet twb; then
    die "the Time Will Bill service (twb) is not running. Check: journalctl -u twb -n 30 --no-pager"
  fi
fi

normalize_address() {
  local host="$1"
  host="$(printf '%s' "$host" | sed 's/^[[:space:]]*//; s/[[:space:]]*$//')"
  host="${host#https://}"
  host="${host#http://}"
  host="${host%/}"
  host="$(printf '%s' "$host" | tr '[:upper:]' '[:lower:]')"
  printf '%s' "$host"
}

validate_address() {
  local host="$1"
  local label
  local -a labels
  [ -n "$host" ] || return 1
  [ "${#host}" -le 253 ] || return 1
  [[ "$host" =~ ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$ ]] || return 1
  [[ "$host" != *..* ]] || return 1
  IFS='.' read -r -a labels <<< "$host"
  for label in "${labels[@]}"; do
    [ -n "$label" ] && [ "${#label}" -le 63 ] || return 1
    [[ "$label" != -* && "$label" != *- ]] || return 1
  done
}

validate_token() {
  local token="$1"
  [ -n "$token" ] || return 1
  [ "${#token}" -le 4096 ] || return 1
  [[ "$token" =~ ^[A-Za-z0-9+/=_-]+$ ]] || return 1
}

if [ -z "$MODE" ]; then
  printf '\nHow will people reach this computer?\n'
  printf '  1) Rented server with a public web address (Caddy gets https by itself)\n'
  printf '  2) Office computer with a Cloudflare tunnel (no open ports)\n'
  printf 'Choose 1 or 2: '
  read -r choice
  case "$choice" in
    1|caddy) MODE="caddy" ;;
    2|tunnel) MODE="tunnel" ;;
    *) die "choose 1 or 2." ;;
  esac
fi

case "$MODE" in
  caddy|tunnel) ;;
  *) die "mode must be caddy or tunnel." ;;
esac

if [ -z "$ADDRESS" ]; then
  printf 'Public web address (for example time.example.com): '
  read -r ADDRESS
fi
ADDRESS="$(normalize_address "$ADDRESS")"
validate_address "$ADDRESS" || die "the web address is not valid: $ADDRESS"

if [ "$MODE" = "caddy" ]; then
  if ! command -v caddy >/dev/null 2>&1; then
    die "Caddy is not installed. Follow /usr/share/doc/twb/GUIDE-RENTED-SERVER.md first."
  fi

  mkdir -p /etc/caddy
  if [ -f "$CADDYFILE" ]; then
    backup="$CADDYFILE.bak.$(date +%Y%m%d-%H%M%S)"
    cp -a "$CADDYFILE" "$backup"
    printf 'Saved the old Caddyfile as %s\n' "$backup"
  fi

  tmp="$(mktemp /etc/caddy/Caddyfile.XXXXXX)"
  umask 022
  cat > "$tmp" <<EOF
# Time Will Bill
$ADDRESS {
    reverse_proxy 127.0.0.1:$TWB_PORT
}
EOF
  if ! caddy validate --config "$tmp" --adapter caddyfile >/dev/null 2>&1; then
    rm -f "$tmp"
    die "Caddy did not accept the new configuration."
  fi
  chmod 0644 "$tmp"
  mv -f "$tmp" "$CADDYFILE"

  systemctl enable caddy >/dev/null 2>&1 || true
  if ! systemctl restart caddy; then
    die "Caddy did not start. Check: journalctl -u caddy -n 30 --no-pager"
  fi
  sleep 1
  if ! systemctl is-active --quiet caddy; then
    die "Caddy is not running. Check: journalctl -u caddy -n 30 --no-pager"
  fi

  printf '\nCaddy is set up for https://%s\n' "$ADDRESS"
  printf 'Open https://%s in a browser to finish setup.\n' "$ADDRESS"
  printf 'If the page does not open, check that ports 80 and 443 are open in your server provider firewall.\n'
  exit 0
fi

# Tunnel mode
if ! command -v cloudflared >/dev/null 2>&1; then
  die "cloudflared is not installed. Follow /usr/share/doc/twb/GUIDE-OFFICE-TUNNEL.md first."
fi

TOKEN=""
if [ -n "$TOKEN_FILE" ]; then
  [ -r "$TOKEN_FILE" ] || die "cannot read the token file: $TOKEN_FILE"
  TOKEN="$(head -n 1 "$TOKEN_FILE" | tr -d '\r\n')"
else
  printf 'Cloudflare tunnel token (typing is hidden): '
  read -r -s TOKEN
  printf '\n'
fi
validate_token "$TOKEN" || die "the tunnel token is empty or has wrong characters."

mkdir -p "$CF_DIR"
chmod 0700 "$CF_DIR"
umask 077
token_tmp="$(mktemp "$CF_DIR/token.env.XXXXXX")"
printf 'TUNNEL_TOKEN=%s\n' "$TOKEN" > "$token_tmp"
unset TOKEN
chmod 0600 "$token_tmp"
mv -f "$token_tmp" "$CF_TOKEN_FILE"

tmp_unit="$(mktemp /etc/systemd/system/cloudflared.service.XXXXXX)"
umask 022
cat > "$tmp_unit" <<EOF
[Unit]
Description=Cloudflare Tunnel for Time Will Bill
After=network-online.target twb.service
Wants=network-online.target

[Service]
Type=simple
EnvironmentFile=$CF_TOKEN_FILE
ExecStart=/usr/bin/cloudflared tunnel --no-autoupdate run
Restart=always
RestartSec=5
NoNewPrivileges=true

[Install]
WantedBy=multi-user.target
EOF
chmod 0644 "$tmp_unit"
mv -f "$tmp_unit" "$CF_UNIT"

systemctl daemon-reload
systemctl enable cloudflared >/dev/null 2>&1 || true
systemctl restart cloudflared >/dev/null 2>&1 || true
sleep 3
if ! systemctl is-active --quiet cloudflared; then
  printf 'The Cloudflare tunnel did not start.\n' >&2
  printf 'Check the token and the tunnel in Cloudflare, then run: journalctl -u cloudflared -n 30 --no-pager\n' >&2
  exit 1
fi

printf '\nThe Cloudflare tunnel is running.\n'
printf 'In Cloudflare, the public hostname must point to HTTP http://127.0.0.1:%s\n' "$TWB_PORT"
printf 'Open https://%s in a browser to finish setup.\n' "$ADDRESS"
