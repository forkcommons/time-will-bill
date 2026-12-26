#!/bin/sh
# The data folder and the service user are kept.
systemctl daemon-reload >/dev/null 2>&1 || true
if [ -d /var/lib/twb ]; then
  echo "Time Will Bill was removed. Your data was kept in: /var/lib/twb"
fi
exit 0
