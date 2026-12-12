#!/usr/bin/env python3
"""Pure-Python scope checks for the RDB-only TimeSeries comparison correction."""
from copy import deepcopy
import hashlib
import importlib.util
import json
from pathlib import Path
import sys

ROOT = Path('/workspace/scratch/fd521fa394e3')
SCRIPT = 'tools/redis_compat/module_capability_roundtrip.py'
sys.path.insert(0, str(ROOT / 'timeseries-current/tools/redis_compat'))


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    control_path = ROOT / 'validation/timeseries-rdb-memory-control/report.json'
    control = json.loads(control_path.read_text())
    assert control['complete']
    report = {'complete': False, 'control_sha256': sha(control_path),
              'script_sha256': sha(Path(__file__)), 'checks': []}
    for name in ('timeseries-current-parent', 'timeseries-current'):
        path = ROOT / name / SCRIPT
        spec = importlib.util.spec_from_file_location(name.replace('-', '_'), path)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        clean = module.rdb_observation
        cls = module.TimeSeries
        count = 0
        for cell in control['cases']:
            for key in cell['before']:
                for protocol in (2, 3):
                    before = deepcopy(cell['before'][key])
                    after = deepcopy(cell['after'][key])
                    if protocol == 3:
                        # Exercise the wire decoder's exact RESP3 map structure.
                        # Nested fields are untouched because only this map is parsed.
                        for value in (before, after):
                            info = value['data']['info'][1]
                            value['data']['info'] = ['%', [[info[i], info[i + 1]]
                                                          for i in range(0, len(info), 2)]]
                    original_before, original_after = deepcopy(before), deepcopy(after)
                    assert clean(cls, before) == clean(cls, after)
                    assert before == original_before and after == original_after
                    count += 1
        base = deepcopy(control['cases'][0]['before']['series:compressed:sum'])
        original = deepcopy(base)
        for field in ('kind', 'expiry', 'dump'):
            changed = deepcopy(base)
            changed[field] = ['+', 'deliberate mismatch']
            assert clean(cls, changed) != clean(cls, base), field
            count += 1
        for field in ('get', 'range', 'latest'):
            changed = deepcopy(base)
            changed['data'][field] = ['+', 'deliberate mismatch']
            assert clean(cls, changed) != clean(cls, base), field
            count += 1
        info = base['data']['info'][1]
        for index in range(0, len(info), 2):
            if info[index] == ['+', 'memoryUsage']:
                continue
            changed = deepcopy(base)
            changed['data']['info'][1][index + 1] = ['+', 'deliberate mismatch']
            assert clean(cls, changed) != clean(cls, base), info[index]
            count += 1
        assert clean(object, base) is base  # No weakening of Probabilistic or another module.
        assert base == original
        for invalid in ('missing', 'duplicate', 'type', 'negative', 'odd', 'map', 'bulk'):
            changed = deepcopy(base)
            info = changed['data']['info'][1]
            index = next(i for i in range(0, len(info), 2) if info[i] == ['+', 'memoryUsage'])
            if invalid == 'missing':
                del info[index:index + 2]
            elif invalid == 'duplicate':
                info.extend(deepcopy(info[index:index + 2]))
            elif invalid == 'type':
                info[index + 1] = ['+', '189']
            elif invalid == 'negative':
                info[index + 1] = [':', '-1']
            elif invalid == 'odd':
                info.append(['+', 'extra'])
            elif invalid == 'map':
                changed['data']['info'] = ['%', [[['+', 'memoryUsage']]]]
            elif invalid == 'bulk':
                changed['data']['info'] = ['$', '00']
            try:
                clean(cls, changed)
            except AssertionError:
                count += 1
            else:
                raise AssertionError(('malformed INFO accepted', invalid))
        report['checks'].append({'worktree': name, 'helper_sha256': sha(path),
                                 'assertion_cases': count + 2, 'complete': True})
    assert report['checks'][0]['helper_sha256'] == report['checks'][1]['helper_sha256']
    report['complete'] = True
    destination = ROOT / 'validation/timeseries-rdb-helper-check.json'
    destination.write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
