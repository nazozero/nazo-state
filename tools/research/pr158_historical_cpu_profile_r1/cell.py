#!/usr/bin/env python3
"""One owned diagnostic process group; no new load generator or product build."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import sys
import traceback
from types import SimpleNamespace

from owned import require, save
from profile_adapter import Adapter, Children, PerfWindow

HERE = Path(__file__).resolve().parent


def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def verify_frozen(pins):
    for name, expected in pins['frozen_files'].items():
        path = HERE / name
        require(path.stat().st_size == expected['bytes'] and digest(path) == expected['sha256'],
                'inherited measurement source changed')


def preflight(request, output, children):
    perf = request['perf']
    require(os.getuid() != 0, 'ordinary runner user required')
    children.capture([perf, '--version'], 'perf-version')
    children.capture([perf, 'version', '--build-options'], 'perf-build-options')
    children.capture([request['readelf'], '--version'], 'readelf-version')
    children.capture([request['addr2line'], '--version'], 'addr2line-version')
    children.capture([request['ldd'], '--version'], 'loader-version')
    binaries = request['import']['members']
    for index, (name, row) in enumerate(binaries.items()):
        if '/bin/' not in name and not name.endswith('/wire-driver'):
            continue
        report = children.capture([request['readelf'], '--file-header', '--section-headers',
                                   '--notes', '--wide', row['path']], 'elf-' + str(index))
        text = report.read_text()
        require('.debug_line' in text and '.eh_frame' in text, 'pinned ELF lacks line/unwind sections')
    save(output / 'preflight.json', dict(complete=True, product_executed=False,
         note='Only identity/section/tool commands. Event attachment and control ACKs remain actual per-cell gates.'))


def measure(request, output, children):
    pins = json.loads((HERE / 'artifact-pins.json').read_text())
    verify_frozen(pins)
    sys.path.insert(0, str(HERE / 'frozen'))
    import measurement
    plan = json.loads((HERE / 'plan.json').read_text())
    case = request['case']
    require(case['mode'] == 'memory' and case['ms'] == 4000 and case['max_ms'] <= 60000,
            'diagnostic Memory duration contract differs')
    profile = output / 'profile'
    profile.mkdir()
    temporary = output / 'temporary'
    temporary.mkdir()
    kind = 'server' if case['surface'].startswith('tcp') else 'native-driver'
    manifest = request['manifest']
    expected = request['import']['members'][manifest['binaries'][kind]['retained_path']]
    window = PerfWindow(request['perf'], plan, profile, children, expected)
    adapter = Adapter(measurement, children, window, output)
    adapter.install()
    a = SimpleNamespace(keys=case['keys'], tcp4_keys=case['keys'], value_bytes=case['value_bytes'],
                        tcp4_value_bytes=case['value_bytes'], resident_keys=0, key_bytes=case['key_bytes'],
                        pipeline=case['pipeline'], max_batches=case['max_batches'], min_batches=case['min_batches'],
                        tail_min_batches=case['tail_min_batches'], max_ms=case['max_ms'], ms=case['ms'],
                        max_wal_mib=case['max_wal_mib'], storage=temporary, retain_raw=True,
                        server_cpus=request['topology']['server_cpus'], client_cpus=request['topology']['client_cpus'],
                        shared_reads=False, timeout=120)
    os.sched_setaffinity(0, a.client_cpus)
    state = dict(complete=False, diagnostic_only=True, result=None, failures=[])
    try:
        state['result'] = measurement.run_cell(a, manifest, manifest['binaries']['wire-driver']['path'],
                         (case['surface'], case['mode'], case['workload']), request['role'], request['block'], output)
        require(state['result']['minimum_batches_met'] and state['result']['time_target_met'],
                'original minimum sample or time contract unmet')
    except BaseException as error:
        state['failures'].append(dict(stage='original-run-cell', type=type(error).__name__,
                                     message=str(error), traceback=traceback.format_exc()))
    finally:
        try:
            window.stop(normal=False)
        except BaseException as error:
            state['failures'].append(dict(stage='perf-retire', type=type(error).__name__, message=str(error)))
        cleanup = children.retire()
        state['cleanup_before_original_archive'] = cleanup
        if cleanup['complete']:
            try:
                adapter.archive(cleanup)
            except BaseException as error:
                state['failures'].append(dict(stage='original-archive', type=type(error).__name__, message=str(error)))
        else:
            state['failures'].append(dict(stage='cleanup', message='unproven: private raw retained without hashing'))
        save(output / 'measurement-state.json', state)
    if not state['failures']:
        try:
            state['profile_quality'] = window.reports()
        except BaseException as error:
            state['failures'].append(dict(stage='perf-reports', type=type(error).__name__,
                                         message=str(error), traceback=traceback.format_exc()))
        finally:
            state['cleanup_after_reports'] = children.retire()
    state['complete'] = not state['failures'] and state.get('cleanup_after_reports', {}).get('complete', False)
    save(output / 'measurement-state.json', state)
    require(state['complete'], 'diagnostic cell incomplete; all safe raw evidence remains')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--request', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    require(os.getpgrp() == os.getpid(), 'cell must be launched in its own process group')
    require(not os.environ.get('GITHUB_TOKEN') and not os.environ.get('GH_TOKEN'),
            'artifact credential must not enter product process environments')
    os.environ.update(LC_ALL='C', PERF_PAGER='cat', PAGER='cat', DEBUGINFOD_URLS='', PERF_CONFIG='/dev/null')
    request = json.loads(args.request.read_text())
    args.output.mkdir(exist_ok=False)
    children = Children(args.output)
    failure = None
    try:
        if request['kind'] == 'preflight':
            preflight(request, args.output, children)
        else:
            measure(request, args.output, children)
    except BaseException as error:
        failure = dict(type=type(error).__name__, message=str(error), traceback=traceback.format_exc())
    finally:
        cleanup = children.retire()
        save(args.output / 'worker.json', dict(complete=failure is None and cleanup['complete'],
             failure=failure, cleanup=cleanup, uid=os.getuid(), pid=os.getpid(), pgrp=os.getpgrp(),
             controller_affinity=sorted(os.sched_getaffinity(0))))
    if failure is not None or not cleanup['complete']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
