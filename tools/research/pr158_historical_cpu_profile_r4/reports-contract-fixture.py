#!/usr/bin/env python3
"""Replay the complete reports method using fixed R3 outputs; never start a child."""
import argparse
import copy
import gzip
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import traceback
from unittest.mock import patch

from owned import require, save
from profile_adapter import PerfWindow

HERE = Path(__file__).resolve().parent
LABELS = ('evlist', 'buildids', 'self-report', 'inclusive-report', 'stacks', 'sample-index')
TIMEOUTS = (60, 60, 120, 120, 120, 120)


def identity(path):
    with path.open('rb') as stream:
        digest = hashlib.file_digest(stream, 'sha256').hexdigest()
    return dict(bytes=path.stat().st_size, sha256=digest)


def forbid_process(*args, **kwargs):
    raise AssertionError('the offline reports fixture must not start perf, a tool, or a product')


class RecordedCapture:
    """Return actual report paths from a sibling of the profile directory."""
    def __init__(self, original_work, directory, profile, recorded_children):
        self.original_work = original_work
        self.directory = directory
        self.profile = profile
        self.expected = [row for row in recorded_children if row['label'] in LABELS]
        require([row['label'] for row in self.expected] == list(LABELS),
                'the actual report command roster or order differs')
        require(all(row.get('reaped') and row.get('exit_code') == 0 for row in self.expected),
                'fixture inputs are not six successfully retired actual report tools')
        self.calls = []

    def capture(self, command, label, seconds=60):
        number = len(self.calls)
        require(number < len(LABELS), 'unexpected additional report command')
        row = self.expected[number]
        expected = row['command'].copy()
        expected[0] = 'offline-perf-must-not-run'
        expected[expected.index('--input') + 1] = str(self.profile / 'perf.data')
        require(label == LABELS[number] and seconds == TIMEOUTS[number],
                'report label, order or timeout changed')
        require(list(map(str, command)) == expected, 'report argv changed beyond local input paths')
        output = self.directory / (label + '.stdout.txt')
        for stream in ('stdout', 'stderr'):
            source = self.original_work / (label + '.' + stream + '.txt')
            destination = self.directory / source.name
            with source.open('rb') as raw, destination.open('xb') as target:
                shutil.copyfileobj(raw, target)
        require(output.parent != self.profile and not (self.profile / output.name).exists(),
                'fixture accidentally masked the wrong-directory bug')
        self.calls.append(dict(label=label, seconds=seconds, argv=expected,
                               returned_path=str(output), identity=identity(output)))
        return output


def replay(window_type, label, temporary, original_work, plan, record, children, data):
    directory = temporary / label
    directory.mkdir()
    profile, outputs = directory / 'profile', directory / 'tool-output'
    profile.mkdir()
    outputs.mkdir()
    # Both branches read the same fully verified data. The file remains inside
    # this exclusively created TemporaryDirectory and is removed on exit.
    target_data = profile / 'perf.data'
    target_data.hardlink_to(data)
    capture = RecordedCapture(original_work, outputs, profile, children)
    window = window_type('offline-perf-must-not-run', plan, profile, capture,
                         record['target']['imported_binary'])
    window.record = copy.deepcopy(record)
    require(window.record['complete'] and not window.record.get('data_reports_complete', False),
            'R3 window state must remain an incomplete reports result')
    window.persist()
    try:
        quality = window.reports()
    except FileNotFoundError as error:
        require(label == 'r3-counterexample', 'candidate still reads the wrong report path')
        require(Path(error.filename) == profile / 'stacks.stdout.txt',
                'reference failure is not the actual R3 path error')
        require([row['label'] for row in capture.calls] == list(LABELS),
                'reference failed before completing all six report captures')
        require(not window.record.get('data_reports_complete', False),
                'failed reference reported completion')
        require(not (profile / 'quality.json').exists(), 'failed reference wrote accepted quality')
        return dict(expected_failure=True, type=type(error).__name__, path=str(error.filename),
                    commands=capture.calls, data_header=json.loads((profile / 'data-header.json').read_text()))
    require(label == 'r4-candidate', 'old R3 adapter unexpectedly passed the path counterexample')
    require([row['label'] for row in capture.calls] == list(LABELS), 'candidate skipped a report')
    require(quality['complete'] and window.record.get('data_reports_complete') is True,
            'candidate did not publish the original quality and completion gates')
    persisted = json.loads((profile / 'quality.json').read_text())
    normalized = json.loads(json.dumps(quality))
    require(persisted == normalized, 'published quality differs from the method result')
    require(json.loads((profile / 'window.json').read_text())['data_reports_complete'] is True,
            'completed reports state was not persisted')
    require(not (profile / 'stacks.stdout.txt').exists(), 'candidate depended on a shadow stack file')
    return dict(complete=True, quality=quality, commands=capture.calls,
                quality_identity=identity(profile / 'quality.json'),
                capture_output_parent_differs=True, no_profile_stack_shadow=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--records', required=True, type=Path)
    parser.add_argument('--reference-adapter', required=True, type=Path)
    parser.add_argument('--scratch', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    require(not args.output.exists(), 'refusing to replace an existing fixture receipt')
    result = dict(schema='pr158-profile-reports-contract-fixture-r4', complete=False,
                  scope='Offline full reports-method replay of immutable R3 outputs; no perf/tool/product process',
                  actual_product_or_tool_execution=False, historical_r3_accepted=False,
                  reference=None, candidate=None, failure=None)
    try:
        pins = json.loads((HERE / 'reports-fixture-pins.json').read_text())
        records = args.records.resolve(strict=True)
        checked = {}
        for relative, expected in pins['files'].items():
            path = (records / relative).resolve(strict=True)
            require(path.is_relative_to(records) and not (records / relative).is_symlink(),
                    'fixture input escaped the supplied records tree')
            actual = identity(path)
            require(actual == expected, 'R3 fixture input identity differs: ' + relative)
            checked[relative] = actual
        require(identity(args.reference_adapter) == pins['reference_adapter'],
                'reference is not the frozen R3 profile adapter')
        require(identity(HERE / 'profile_adapter.py') == pins['candidate_adapter'],
                'candidate is not the frozen two-line R4 correction')
        for name, expected in pins['support_files'].items():
            require(identity(HERE / name) == expected, 'support source changed: ' + name)
        result['inputs'] = checked
        result['reference_adapter'] = pins['reference_adapter']
        result['candidate_adapter'] = pins['candidate_adapter']
        work = records / pins['work_relative_path']
        record = json.loads((work / 'profile/window.json').read_text())
        plan = json.loads((records / 'plan.json').read_text())
        cleanup = json.loads((work / 'cleanup.json').read_text())
        require(cleanup['complete'] and not cleanup['errors'] and not cleanup['remaining_group_members'],
                'actual R3 tools were not fully reaped before retained fixture outputs')
        children = cleanup['children']
        require(args.scratch.is_dir(), 'scratch parent must exist')
        with tempfile.TemporaryDirectory(prefix='pr158-reports-contract-', dir=args.scratch) as raw_temporary:
            temporary = Path(raw_temporary)
            data = temporary / 'actual-r3-perf.data'
            digest, count = hashlib.sha256(), 0
            with gzip.open(work / 'profile/perf.data.gz', 'rb') as encoded, data.open('xb') as target:
                while chunk := encoded.read(1024 * 1024):
                    count += len(chunk)
                    require(count <= pins['uncompressed_data']['bytes'], 'fixture data exceeds its pinned size')
                    digest.update(chunk)
                    target.write(chunk)
            decoded = dict(bytes=count, sha256=digest.hexdigest())
            require(decoded == pins['uncompressed_data'], 'R3 gzip did not reproduce its exact data')
            result['decoded_data'] = decoded
            with patch.object(subprocess, 'Popen', forbid_process), patch.object(subprocess, 'run', forbid_process):
                spec = importlib.util.spec_from_file_location('profile_r3_reference', args.reference_adapter)
                require(spec is not None and spec.loader is not None, 'cannot load exact reference source')
                reference = importlib.util.module_from_spec(spec)
                spec.loader.exec_module(reference)
                result['reference'] = replay(reference.PerfWindow, 'r3-counterexample', temporary,
                                             work, plan, record, children, data)
                result['candidate'] = replay(PerfWindow, 'r4-candidate', temporary,
                                             work, plan, record, children, data)
            for name, expected in pins['expected_quality_subset'].items():
                require(result['candidate']['quality'][name] == expected,
                        'recorded quality result differs: ' + name)
            original_header = json.loads((work / 'profile/data-header.json').read_text())
            require(result['reference']['data_header'] == original_header ==
                    result['candidate']['quality']['data_header'],
                    'reports replay changed the actual finalized-header result')
        result['temporary_data_removed'] = not temporary.exists()
        require(result['temporary_data_removed'], 'temporary decoded data remained')
        result['complete'] = True
    except BaseException as error:
        result['failure'] = dict(type=type(error).__name__, message=str(error), traceback=traceback.format_exc())
    save(args.output, result)
    if not result['complete']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
