#!/usr/bin/env python3
"""Narrow frozen-ELF full-to-full RDB correctness control; never a benchmark."""
from contextlib import closing
from copy import deepcopy
import json
from pathlib import Path
import sys
import time

ROOT = Path('/workspace/scratch/fd521fa394e3')
HELPERS = ROOT / 'timeseries-current/tools/redis_compat'
sys.path.insert(0, str(HELPERS))
from matrix import running
from module_capability_roundtrip import TimeSeries, command, observe
from vector_capability_roundtrip import require, sha256
from wire import Connection, recording


def memory_and_rest(observation):
    copy = deepcopy(observation)
    info = copy['data']['info']
    require(info[0], '*', 'RESP2 TS.INFO array')
    values = info[1]
    assert isinstance(values, list) and len(values) % 2 == 0
    positions = [index for index in range(0, len(values), 2)
                 if values[index] == ['+', 'memoryUsage']]
    require(len(positions), 1, 'exactly one physical-size field')
    index = positions[0]
    size = values[index + 1]
    require(size[0], ':', 'physical size is an integer')
    assert int(size[1]) >= 0
    del values[index:index + 2]
    return int(size[1]), copy


def main():
    output = ROOT / 'validation/timeseries-rdb-memory-control'
    output.mkdir(exist_ok=False)
    report = {'complete': False, 'kind': 'frozen-ELF correctness only', 'cases': [],
              'original_failure_report_sha256': sha256(
                  ROOT / 'validation/timeseries-capability-roundtrip/report.json'),
              'script_sha256': sha256(Path(__file__)),
              'helper_sources': {str(path): sha256(path) for path in (
                  HELPERS / 'module_capability_roundtrip.py',
                  HELPERS / 'vector_capability_roundtrip.py',
                  HELPERS / 'matrix.py', HELPERS / 'wire.py')}}
    deadline = time.time_ns() // 1_000_000 + 3_600_000
    cells = (
        ('e4-release', 'baseline-e4-serial2-ci',
         'e4a40e4b7482520bbe78d6feb6a8da38b26fdd8f',
         'e8d20d09677147d9203f862024ac2727b813f4a0f6a37d5e1235b0dc9eb2b329',
         'O3 ThinLTO production; correctness control only'),
        ('timeseries-full', 'timeseries-capability-runtime-candidate-default',
         '3e6ca8e6bc02e200fb7cd83a270442454da1bdce',
         '5d98944cf2dec0c8cc1d0f84d9db6d6ae25ac023576ba12968337de0849408d6',
         'O0 debug assertions; correctness control only'),
    )
    with recording() as observations:
        try:
            for label, bundle, head, expected_hash, profile in cells:
                binary = ROOT / 'validation' / bundle / 'server'
                require(sha256(binary), expected_hash, 'exact frozen server')
                directory = output / label
                directory.mkdir()
                snapshots = directory / 'snapshots'
                snapshots.mkdir()
                native = directory / 'native'
                cell = {'complete': False, 'label': label, 'source_head': head,
                        'binary': str(binary), 'binary_sha256': expected_hash,
                        'profile': profile, 'protocol': 2, 'mode': 'write',
                        'deadline_ms': deadline, 'stages': []}
                report['cases'].append(cell)

                def stage(name, persisted):
                    folder = directory / name
                    folder.mkdir()
                    args = command(binary, native if persisted else None, 'write', snapshots)
                    cell['stages'].append({'name': name, 'command': args})
                    return running(args, folder)

                with stage('full-before', True) as port, closing(Connection(port, 2)) as conn:
                    keys = TimeSeries.seed(conn)
                    before = {}
                    for index, key in enumerate(keys):
                        require(conn.request('PEXPIREAT', key, deadline), [':', '1'], 'expiry')
                        if index % 2 == 0:
                            require(conn.request('BLESS', 'SET', key, 'NO-EVICT'),
                                    [':', '1'], 'source no-evict')
                        before[key] = observe(conn, TimeSeries, key)
                    require(conn.request('SAVE'), ['+', 'OK'], 'full RDB save')
                    require(conn.request('NZSYNC'), ['+', 'OK'], 'native barrier')
                cell['before'] = before
                rdb = snapshots / 'modules.rdb'
                cell['rdb_sha256'] = sha256(rdb)
                after = {}
                memory = {}
                with stage('full-memory-import', False) as port, closing(Connection(port, 2)) as conn:
                    for key, expected in before.items():
                        actual = observe(conn, TimeSeries, key)
                        after[key] = actual
                        old_size, old_rest = memory_and_rest(expected)
                        new_size, new_rest = memory_and_rest(actual)
                        require(new_rest, old_rest, 'all non-memory fields exactly equal')
                        require(old_size - new_size, 8 if key.endswith(':sum') else 0,
                                'only redundant latest-value bytes disappear')
                        memory[key] = {'before': old_size, 'after': new_size,
                                       'delta': new_size - old_size}
                    # Retention has already discarded old source samples. The
                    # restored open aggregate must still close the same bucket.
                    TimeSeries.continue_after_recovery(conn, 2)
                cell['after'] = after
                cell['memory_usage'] = memory
                cell['all_other_info_fields_and_dump_type_ttl_reads_equal'] = True
                cell['restored_open_bucket_continuation_passed'] = True
                require(sha256(rdb), cell['rdb_sha256'], 'control leaves source RDB intact')
                cell['complete'] = True
            require(report['cases'][0]['before'], report['cases'][1]['before'],
                    'both exact servers begin with identical wire observations')
            require(report['cases'][0]['after'], report['cases'][1]['after'],
                    'both exact servers reproduce identical RDB import observations')
            report['complete'] = True
        except BaseException as error:
            report['failure'] = repr(error)
            raise
        finally:
            report['observations'] = observations
            (output / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({'complete': report['complete'], 'report': str(output / 'report.json'),
                      'report_sha256': sha256(output / 'report.json'),
                      'cases': [{k: cell[k] for k in ('label', 'complete', 'memory_usage')}
                                for cell in report['cases']]}, indent=2))


if __name__ == '__main__':
    main()
