#!/bin/sh
# Stop and disable the service only when the package is removed.
# On an upgrade the new package stops and starts the service itself.
case "${1:-}" in
  remove|0)
    systemctl stop twb >/dev/null 2>&1 || true
    systemctl disable twb >/dev/null 2>&1 || true
    ;;
esac
exit 0
