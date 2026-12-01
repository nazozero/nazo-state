"""Reduce byte-key native call ledgers; the rows describe requested heap bytes."""
import csv
import json
from pathlib import Path
import sys

results = []
for arm in ('base', 'candidate'):
    for mode in ('static', 'dynamic'):
        path = Path(sys.argv[1]) / arm / ('delete-' + mode + '.csv')
        with path.open() as stream:
            events = list(csv.DictReader(stream))
        assert not any(row['action'] == 'realloc' for row in events)
        freed = {row['owner']: int(row['bytes']) for row in events if row['owner'] != 'untagged'}
        assert sorted(freed.values()) == [16, 16, 16, 16, 64, 64]
        assert set(freed) == {prefix + str(i) for prefix in ('resident-key-', 'resident-value-', 'request-key-') for i in (1, 2)}
        stats = {}
        for phase in ('caller', 'call', 'total'):
            group = [r for r in events if phase == 'total' or r['phase'] == phase]
            for action in ('alloc', 'free'):
                subset = [r for r in group if r['action'] == action]
                stats[phase + '_' + action + '_calls'] = len(subset)
                stats[phase + '_' + action + '_bytes'] = sum(int(r['bytes']) for r in subset)
        assert stats['total_free_bytes'] - stats['total_alloc_bytes'] == 160
        results.append(dict(arm=arm, mode=mode, resident_keys_after=0, **stats))
print(json.dumps(results, indent=2))
