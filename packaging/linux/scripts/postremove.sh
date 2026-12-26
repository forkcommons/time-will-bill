#!/bin/sh
# The data folder and the service user are kept.
systemctl daemon-reload >/dev/null 2>&1 || true
case "${1:-}" in
  remove|0)
    if [ -d /var/lib/twb ]; then
      echo "Time Will Bill was removed. Your data was kept in: /var/lib/twb"
    fi
    ;;
esac
exit 0
