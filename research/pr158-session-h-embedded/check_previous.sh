#!/usr/bin/env bash
# Historical adverse c776 cell. Single connection, same driver, actual default 4-worker server.
set -euo pipefail
export H_CORE=168
test ! -e finalTCP1.jsonl
sed -e 's/^    n = 4$/    n = 1/' -e "s/^    cells = .*/    cells = ['mixed50', 'push']/" tcp4.py >tcp1.py
python3 tcp1.py base,head,aa,ship 6 1 >finalTCP1.jsonl
H_OP=take H_ITER=42000 python3 profile.py base-builtin:byte ship-builtin:byte ship-builtin:native >samples-take.jsonl
H_OP=resize H_ITER=150000 python3 profile.py base-builtin:byte ship-builtin:byte >samples-resize.jsonl
H_OP=set python3 profile.py ship-builtin:byte ship-builtin:native >samples-new.jsonl
date -u
echo done
