#!/bin/sh
# Stop an older service before its program file is replaced.
systemctl stop twb >/dev/null 2>&1 || true
exit 0
