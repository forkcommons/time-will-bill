#!/bin/bash
# Remove Time Will Bill from this Mac and keep the data.
set -euo pipefail

PLIST="/Library/LaunchAgents/org.forkcommons.timewillbill.plist"
APP="/Applications/Time Will Bill.app"

SUDO=""
if [ "$(id -u)" -ne 0 ]; then
  SUDO="sudo"
fi

TARGET_USER="${SUDO_USER:-$(/usr/bin/id -un)}"
CONSOLE_USER="$(/usr/bin/stat -f %Su /dev/console 2>/dev/null || true)"
if [ -z "$CONSOLE_USER" ] || [ "$CONSOLE_USER" = "root" ] || [ "$CONSOLE_USER" = "loginwindow" ]; then
  CONSOLE_USER="$(/usr/bin/who | /usr/bin/awk '$1 != "root" {print $1; exit}')"
fi

for user in "$TARGET_USER" "$CONSOLE_USER"; do
  if [ -n "$user" ]; then
    uid="$(/usr/bin/id -u "$user" 2>/dev/null || true)"
    if [ -n "$uid" ] && [ -f "$PLIST" ]; then
      if [ "$(id -u)" -eq 0 ] && [ "$uid" != "$(id -u)" ]; then
        /bin/launchctl asuser "$uid" /bin/launchctl bootout "gui/$uid" "$PLIST" >/dev/null 2>&1 || true
      else
        /bin/launchctl bootout "gui/$uid" "$PLIST" >/dev/null 2>&1 || true
      fi
    fi
  fi
done

# Also stop a copy started from the app opened in Finder (not under launchd).
PATTERN='^/Applications/Time Will Bill\.app/Contents/MacOS/(twb|TimeWillBill)( |$)'
for pid in $(/usr/bin/pgrep -f "$PATTERN" 2>/dev/null || true); do
  kill "$pid" 2>/dev/null || true
done
sleep 1

$SUDO rm -f "$PLIST"
$SUDO rm -rf "$APP"

HOME_DIR="$(/usr/bin/dscl . -read "/Users/$TARGET_USER" NFSHomeDirectory 2>/dev/null | /usr/bin/awk '{print $2}' || true)"
if [ -z "$HOME_DIR" ]; then
  HOME_DIR="$HOME"
fi
echo "Time Will Bill was removed. Your data was kept in:"
echo "$HOME_DIR/Library/Application Support/Time Will Bill"
