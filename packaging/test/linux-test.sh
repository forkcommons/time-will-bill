#!/usr/bin/env bash
# Try the Linux packages on a clean Ubuntu computer (GitHub Actions ubuntu-latest).
# Run as root: sudo bash packaging/test/linux-test.sh <old.deb> <new.deb> <old.tar.gz>
set -euo pipefail

OLD_DEB="${1:?old .deb is required}"
NEW_DEB="${2:?new .deb is required}"
OLD_TAR="${3:?old .tar.gz is required}"
PORT="8088"
DATA_DIR="/var/lib/twb"

fail() {
  echo "FAIL: $*" >&2
  echo "--- twb service state" >&2
  systemctl status twb --no-pager 2>&1 | tail -n 20 >&2 || true
  echo "--- twb log" >&2
  journalctl -u twb -n 40 --no-pager 2>&1 >&2 || true
  exit 1
}

cleanup() {
  set +e
  systemctl stop twb >/dev/null 2>&1
  systemctl disable twb >/dev/null 2>&1
  DEBIAN_FRONTEND=noninteractive apt-get remove -y twb >/dev/null 2>&1
  rm -rf "$DATA_DIR" /usr/bin/twb /usr/bin/twb-configure /lib/systemd/system/twb.service /etc/systemd/system/cloudflared.service /etc/cloudflared /var/backups/twb-test 2>/dev/null
  userdel twb >/dev/null 2>&1
  groupdel twb >/dev/null 2>&1
  systemctl daemon-reload >/dev/null 2>&1
}
trap cleanup EXIT

[ "$(id -u)" -eq 0 ] || fail "run this script with sudo"
command -v systemctl >/dev/null 2>&1 || fail "systemd is required"
command -v curl >/dev/null 2>&1 || fail "curl is required"

health() {
  curl -fsS --max-time 3 "http://127.0.0.1:${PORT}/api/v1/health" 2>/dev/null || true
}

wait_health() {
  local want="$1"
  local last=""
  for _ in $(seq 1 60); do
    last="$(health)"
    if printf '%s' "$last" | grep -q "\"version\":\"${want}\""; then
      return 0
    fi
    sleep 1
  done
  echo "last health reply: ${last:-none}" >&2
  return 1
}

if systemctl list-unit-files 2>/dev/null | grep -q '^twb\.service'; then
  fail "twb.service exists before the test"
fi
if [ -e /var/lib/twb ]; then
  fail "$DATA_DIR exists before the test"
fi

echo "== install 0.1.0 .deb"
DEBIAN_FRONTEND=noninteractive apt-get install -y "$OLD_DEB" > /tmp/twb-apt-install.log 2>&1 || { cat /tmp/twb-apt-install.log >&2; fail "deb install"; }
systemctl is-active --quiet twb || fail "twb service is not active after install"
wait_health "0.1.0" || fail "health 0.1.0 after install"
id twb >/dev/null 2>&1 || fail "user twb is missing"
[ -x /usr/bin/twb ] || fail "/usr/bin/twb is missing"
[ -x /usr/bin/twb-configure ] || fail "/usr/bin/twb-configure is missing"
[ -f /lib/systemd/system/twb.service ] || fail "systemd unit is missing"
bash -n /usr/bin/twb-configure || fail "twb-configure has a syntax error"
twb-configure --help >/dev/null || fail "twb-configure --help failed"
systemctl show twb -p User --value | grep -qx 'twb' || fail "service does not run as user twb"
systemctl show twb -p NoNewPrivileges --value | grep -qx 'yes' || fail "NoNewPrivileges is not set"

echo "keep" > "$DATA_DIR/keep.txt"

echo "== restart"
systemctl restart twb
wait_health "0.1.0" || fail "health 0.1.0 after restart"
[ "$(cat "$DATA_DIR/keep.txt")" = "keep" ] || fail "data file changed after restart"

echo "== update to 0.1.1 .deb"
DEBIAN_FRONTEND=noninteractive apt-get install -y "$NEW_DEB" > /tmp/twb-apt-update.log 2>&1 || { cat /tmp/twb-apt-update.log >&2; fail "deb update"; }
systemctl is-active --quiet twb || fail "twb service is not active after update"
wait_health "0.1.1" || fail "health 0.1.1 after update"
[ "$(/usr/bin/twb --version)" = "twb 0.1.1" ] || fail "twb --version after update is $(/usr/bin/twb --version)"
[ "$(cat "$DATA_DIR/keep.txt")" = "keep" ] || fail "data file lost after update"

echo "== remove .deb"
DEBIAN_FRONTEND=noninteractive apt-get remove -y twb > /tmp/twb-apt-remove.log 2>&1 || { cat /tmp/twb-apt-remove.log >&2; fail "deb remove"; }
if systemctl is-active --quiet twb; then fail "twb service is still active after remove"; fi
[ ! -e /usr/bin/twb ] || fail "/usr/bin/twb is still there after remove"
[ "$(cat "$DATA_DIR/keep.txt")" = "keep" ] || fail "remove deleted the data"

echo "== install from .tar.gz"
WORK="$(mktemp -d)"
tar xzf "$OLD_TAR" -C "$WORK"
DIR="$(find "$WORK" -maxdepth 1 -mindepth 1 -type d | head -n 1)"
[ -n "$DIR" ] || fail "tar.gz has no folder"
[ -x "$DIR/install.sh" ] || fail "install.sh is missing or not executable in tar.gz"
( cd "$DIR" && ./install.sh ) || fail "tar.gz install.sh"
wait_health "0.1.0" || fail "health 0.1.0 after tar.gz install"
echo "keep2" > "$DATA_DIR/keep2.txt"
systemctl restart twb
wait_health "0.1.0" || fail "health 0.1.0 after tar.gz restart"
[ "$(cat "$DATA_DIR/keep2.txt")" = "keep2" ] || fail "data file changed after tar.gz restart"
( cd "$DIR" && ./install.sh --uninstall ) || fail "tar.gz uninstall"
[ ! -e /usr/bin/twb ] || fail "tar.gz uninstall left /usr/bin/twb"
[ "$(cat "$DATA_DIR/keep2.txt")" = "keep2" ] || fail "tar.gz uninstall deleted the data"
rm -rf "$WORK"

echo "PASS: Linux deb install, start, health, restart, update, remove, data kept; tar.gz install script works."
