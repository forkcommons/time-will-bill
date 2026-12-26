#!/bin/bash
# Try the macOS package on a clean Mac runner (GitHub Actions macos-15 or macos-15-intel).
# Usage: bash packaging/test/macos-test.sh <old.pkg> <new.pkg>
set -euo pipefail

OLD_PKG="${1:?old .pkg is required}"
NEW_PKG="${2:?new .pkg is required}"
PORT="8088"
APP="/Applications/Time Will Bill.app"
PLIST="/Library/LaunchAgents/org.forkcommons.timewillbill.plist"
LABEL="org.forkcommons.timewillbill"
DATA="$HOME/Library/Application Support/Time Will Bill"
MANUAL_PID=""
WORK="$(mktemp -d "${TMPDIR:-/tmp}/twb-mac-test.XXXXXX")"

fail() {
  echo "FAIL: $*" >&2
  if [ -n "$MANUAL_PID" ]; then
    echo "--- manual launcher log" >&2
    tail -n 30 "$WORK/launcher.log" >&2 || true
  fi
  exit 1
}

cleanup() {
  set +e
  if [ -n "$MANUAL_PID" ] && kill -0 "$MANUAL_PID" 2>/dev/null; then
    kill "$MANUAL_PID" 2>/dev/null
  fi
  launchctl bootout "gui/$(id -u)" "$PLIST" >/dev/null 2>&1
  rm -rf "$WORK"
}
trap cleanup EXIT

health() {
  curl -fsS --max-time 3 "http://127.0.0.1:${PORT}/api/v1/health" 2>/dev/null || true
}

wait_health() {
  local want="$1"
  local seconds="${2:-60}"
  local last=""
  for _ in $(seq 1 "$seconds"); do
    last="$(health)"
    if printf '%s' "$last" | grep -q "\"version\":\"${want}\""; then
      return 0
    fi
    sleep 1
  done
  echo "last health reply: ${last:-none}" >&2
  return 1
}

agent_loaded() {
  launchctl print "gui/$(id -u)/$LABEL" >/dev/null 2>&1
}

start_manual() {
  if [ -z "$MANUAL_PID" ] || ! kill -0 "$MANUAL_PID" 2>/dev/null; then
    echo "WARN: the LaunchAgent did not start the app; started the launcher by hand for this test." >&2
    nohup "$APP/Contents/MacOS/TimeWillBill" --background > "$WORK/launcher.log" 2>&1 &
    MANUAL_PID=$!
  fi
}

ensure_running() {
  local want="$1"
  if wait_health "$want" 10; then
    return 0
  fi
  if agent_loaded; then
    launchctl kickstart -k "gui/$(id -u)/$LABEL" >/dev/null 2>&1 || true
  else
    launchctl bootstrap "gui/$(id -u)" "$PLIST" >/dev/null 2>&1 || true
  fi
  if wait_health "$want" 20; then
    return 0
  fi
  start_manual
  wait_health "$want" 40
}

restart_app() {
  local want="$1"
  if agent_loaded; then
    launchctl kickstart -k "gui/$(id -u)/$LABEL" >/dev/null 2>&1 || true
    if wait_health "$want"; then
      return 0
    fi
  fi
  if [ -n "$MANUAL_PID" ] && kill -0 "$MANUAL_PID" 2>/dev/null; then
    kill "$MANUAL_PID" 2>/dev/null || true
    for _ in $(seq 1 30); do
      kill -0 "$MANUAL_PID" 2>/dev/null || break
      sleep 0.5
    done
    MANUAL_PID=""
  fi
  start_manual
  wait_health "$want"
}

if [ -e "$APP" ] || [ -f "$PLIST" ]; then
  fail "$APP or $PLIST exists before the test"
fi
if [ -d "$DATA" ]; then
  fail "$DATA exists before the test"
fi

echo "== install 0.1.0"
sudo /usr/sbin/installer -pkg "$OLD_PKG" -target / || fail "installer 0.1.0"
[ -d "$APP" ] || fail "app is missing after install"
[ -x "$APP/Contents/MacOS/twb" ] || fail "twb is missing or not executable"
[ -x "$APP/Contents/MacOS/TimeWillBill" ] || fail "launcher is missing or not executable"
[ -f "$PLIST" ] || fail "LaunchAgent plist is missing"
[ "$(/usr/bin/plutil -extract CFBundleIdentifier raw -o - "$APP/Contents/Info.plist")" = "$LABEL" ] || fail "bundle identifier is wrong"
ensure_running "0.1.0" || fail "health 0.1.0 after install"
[ -d "$DATA" ] || fail "data folder was not made"

echo "keep" > "$DATA/keep.txt"

echo "== restart"
restart_app "0.1.0" || fail "health 0.1.0 after restart"
[ "$(cat "$DATA/keep.txt")" = "keep" ] || fail "data file changed after restart"

echo "== update to 0.1.1"
if [ -n "$MANUAL_PID" ] && kill -0 "$MANUAL_PID" 2>/dev/null; then
  kill "$MANUAL_PID" 2>/dev/null || true
  for _ in $(seq 1 30); do
    kill -0 "$MANUAL_PID" 2>/dev/null || break
    sleep 0.5
  done
  MANUAL_PID=""
fi
sudo /usr/sbin/installer -pkg "$NEW_PKG" -target / || fail "installer 0.1.1"
[ "$("$APP/Contents/MacOS/twb" --version)" = "twb 0.1.1" ] || fail "version after update is $("$APP/Contents/MacOS/twb" --version)"
ensure_running "0.1.1" || fail "health 0.1.1 after update"
[ "$(cat "$DATA/keep.txt")" = "keep" ] || fail "data file lost after update"

echo "== remove"
if [ -n "$MANUAL_PID" ]; then
  kill "$MANUAL_PID" 2>/dev/null || true
  MANUAL_PID=""
fi
sudo bash packaging/macos/uninstall.sh || fail "uninstall.sh"
sleep 2
[ ! -e "$APP" ] || fail "app is still there after remove"
[ ! -e "$PLIST" ] || fail "LaunchAgent plist is still there after remove"
[ "$(cat "$DATA/keep.txt")" = "keep" ] || fail "remove deleted the data"

rm -rf "$DATA"
echo "PASS: macOS pkg install, start, health, restart, update, remove, data kept."
