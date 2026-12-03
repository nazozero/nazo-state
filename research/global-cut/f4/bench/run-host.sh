#!/bin/sh
# Run from a fresh copy of rebuild.sh's run/ on each exclusive measurement host.
set -eu
cd "$(dirname "$0")"
host=$1
case "$host" in 0js|78t|bad) ;; *) exit 2 ;; esac
sha256sum -c rebuilt.sha256
python3 memory.py "$host"
for phase in local f4local archive parallel; do python3 panel.py "$host" "$phase"; done
python3 extra.py "$host" parallel_extra
python3 production.py "$host" production
python3 portable.py "$host"
