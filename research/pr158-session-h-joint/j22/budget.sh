#!/bin/bash
# Diagnostic only. The timed product panels have finished on this host.
set -euo pipefail
test "$(cat timed)" = 0
test "$(cat rc)" = 0
test ! -e out/budget.jsonl
unset RUSTFLAGS CARGO_TARGET_DIR H_PROFILE_FD H_REGISTER LD_PRELOAD H158_OBS
sha256sum --quiet -c out/links.txt
python3 -B - <<'PY'
from pathlib import Path
p=Path('session_panel.py').read_text()
i=p.index('    opt={')
j=p.index("    b='bin/sessions-",i)
p=p[:i]+'''    binary = 'burst' if arm.startswith('burst') else 'joint'
    copt='off-cpu-tracking='+('no' if arm.endswith('Off') else 'yes')
'''+p[j:]
Path('meter.py').write_text(p)
PY
sha256sum meter.py budget.sh budget.md bin/sessions-{joint,burst}-builtin >out/budget.id
python3 -B meter.py counters joint,jointOff,burst,burstOff 1 >out/config-calls.jsonl
python3 -B - <<'PY'
import json
rows=list(map(json.loads,open('out/config-calls.jsonl')))
assert len(rows)==32
for v in rows:
    got=v['events'][9]
    if v['arm'].endswith('Off'):
        assert got==0,v
    elif v['arm']=='joint':
        assert got==v['work'],v
    else: assert 0<got<=v['work'],v
PY
cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/budget.before
python3 -B meter.py cpu joint,alias,burst,jointOff,burstOff 6 >out/budget.jsonl
test "$(wc -l <out/budget.jsonl)" = 120
sha256sum --quiet -c out/budget.id
cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/budget.after
echo 0 >done-budget
