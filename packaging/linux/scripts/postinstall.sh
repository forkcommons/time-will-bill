#!/bin/sh
# Make the service user and data folder, then start the service.
set -e

DATA_DIR="/var/lib/twb"
if ! getent group twb >/dev/null 2>&1; then
  groupadd --system twb >/dev/null 2>&1 || true
fi
if ! id -u twb >/dev/null 2>&1; then
  useradd --system --gid twb --home-dir "$DATA_DIR" --shell /usr/sbin/nologin --no-create-home twb >/dev/null 2>&1 || true
fi
install -d -m 0750 -o twb -g twb "$DATA_DIR"

if command -v systemctl >/dev/null 2>&1; then
  systemctl daemon-reload >/dev/null 2>&1 || true
  systemctl enable twb >/dev/null 2>&1 || true
  systemctl restart twb >/dev/null 2>&1 || true
fi
exit 0
