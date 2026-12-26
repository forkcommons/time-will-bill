#!/usr/bin/env bash
# Install or remove Time Will Bill from the unpacked .tar.gz.
#
#   sudo ./install.sh
#   sudo ./install.sh --uninstall
set -euo pipefail

DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
DATA_DIR="/var/lib/twb"
PORT="8088"

usage() {
  cat <<'EOF'
Install Time Will Bill from this folder.

Usage:
  sudo ./install.sh             Install or update Time Will Bill
  sudo ./install.sh --uninstall Remove the program and keep the data
  ./install.sh --help           Show this text
EOF
}

ACTION="install"
case "${1:-}" in
  "") ;;
  --uninstall) ACTION="uninstall" ;;
  -h|--help) usage; exit 0 ;;
  *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
esac

if [ "$(id -u)" -ne 0 ]; then
  echo "Run this script with sudo." >&2
  exit 1
fi

if [ "$ACTION" = "uninstall" ]; then
  systemctl stop twb >/dev/null 2>&1 || true
  systemctl disable twb >/dev/null 2>&1 || true
  rm -f /usr/bin/twb /usr/bin/twb-configure /lib/systemd/system/twb.service
  rm -rf /usr/share/doc/twb
  systemctl daemon-reload >/dev/null 2>&1 || true
  echo "Time Will Bill was removed. Your data was kept in: $DATA_DIR"
  exit 0
fi

if [ ! -f "$DIR/twb" ]; then
  echo "twb is missing from $DIR." >&2
  exit 1
fi

systemctl stop twb >/dev/null 2>&1 || true

if ! getent group twb >/dev/null 2>&1; then
  groupadd --system twb >/dev/null 2>&1 || true
fi
if ! id -u twb >/dev/null 2>&1; then
  useradd --system --gid twb --home-dir "$DATA_DIR" --shell /usr/sbin/nologin --no-create-home twb >/dev/null 2>&1 || true
fi
install -d -m 0750 -o twb -g twb "$DATA_DIR"

install -m 0755 -o root -g root "$DIR/twb" /usr/bin/twb
if [ -f "$DIR/twb-configure" ]; then
  install -m 0755 -o root -g root "$DIR/twb-configure" /usr/bin/twb-configure
fi
install -d -m 0755 /usr/share/doc/twb
if [ -d "$DIR/docs" ]; then
  install -m 0644 "$DIR"/docs/* /usr/share/doc/twb/
fi
if [ -f "$DIR/LICENSE" ]; then
  install -m 0644 -o root -g root "$DIR/LICENSE" /usr/share/doc/twb/LICENSE
fi
install -d -m 0755 /lib/systemd/system
install -m 0644 -o root -g root "$DIR/twb.service" /lib/systemd/system/twb.service

systemctl daemon-reload >/dev/null 2>&1 || true
systemctl enable twb >/dev/null 2>&1 || true
systemctl restart twb >/dev/null 2>&1 || true

if command -v curl >/dev/null 2>&1; then
  ready=0
  for _ in $(seq 1 30); do
    if curl -fsS --max-time 2 "http://127.0.0.1:${PORT}/api/v1/health" >/dev/null 2>&1; then
      ready=1
      break
    fi
    sleep 1
  done
  if [ "$ready" -ne 1 ]; then
    echo "Time Will Bill did not start. Check: journalctl -u twb -n 30 --no-pager" >&2
    exit 1
  fi
fi

echo "Time Will Bill is installed and running on http://127.0.0.1:${PORT}"
echo "Data folder: $DATA_DIR"
if command -v runuser >/dev/null 2>&1; then
  link="$(runuser -u twb -- /usr/bin/twb setup-link --data "$DATA_DIR" 2>/dev/null || true)"
elif command -v sudo >/dev/null 2>&1; then
  link="$(sudo -u twb /usr/bin/twb setup-link --data "$DATA_DIR" 2>/dev/null || true)"
else
  link=""
fi
if [ -n "$link" ]; then
  echo "First setup link: $link"
fi
