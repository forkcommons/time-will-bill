#!/bin/sh
# Stop and disable the service before the unit file is removed.
systemctl stop twb >/dev/null 2>&1 || true
systemctl disable twb >/dev/null 2>&1 || true
exit 0
