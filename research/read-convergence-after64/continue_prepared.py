#!/usr/bin/env python3
"""Resume only the unobserved tail after collector session 8610 disappeared.

The original plan, runner, source and executable remain immutable. No observed
run is repeated. The first missing original attempt may have started; its
status is unknown and is retained as such, not classified as a success.
"""
import datetime
import fcntl
import hashlib
import json
from pathlib import Path
import subprocess
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
OUT = HERE / 'evidence/local-prepared'


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def save(path, obj):
    path.write_text(json.dumps(obj, indent=2) + '\n')


def main():
    plan_path = OUT / 'plan.json'
    plan = json.loads(plan_path.read_text())
    assert sha(HERE / 'run_prepared.py') == plan['runner_sha256']
    assert sha(HERE / 'prepared/src/main.rs') == plan['source_sha256']
    assert sha(plan['plan'][0]['argv'][3]) == plan['binary_sha256']
    assert len(plan['plan']) == 100
    complete = [r for r in plan['plan'] if (OUT / (r['id'] + '.receipt.json')).exists()]
    assert complete == plan['plan'][:95]
    for row in complete:
        receipt = json.loads((OUT / (row['id'] + '.receipt.json')).read_text())
        assert receipt['returncode'] == 0
        assert sha(OUT / (row['id'] + '.stdout.json')) == receipt['stdout_sha256']
    note = OUT / 'INTERRUPTION.json'
    assert not note.exists()
    save(note, {
        'recorded_utc': utc(), 'original_exec_session': '8610',
        'observation': 'write_stdin returned Unknown process id; only first 95 plan receipts exist',
        'cause': 'unknown; original collector terminal exit/log unavailable',
        'completed_original_receipts': 95,
        'first_missing_original_attempt': plan['plan'][95]['id'],
        'first_missing_original_attempt_may_have_started': True,
        'unobserved_original_attempt_is_not_a_success': True,
        'remaining_original_ids': [r['id'] for r in plan['plan'][95:]],
        'completed_observations_repeated': 0,
        'plan_sha256': sha(plan_path), 'continuation_collector_sha256': sha(__file__),
        'reason_for_continuation': 'complete the predeclared unobserved tail, not select by performance',
    })
    for index, row in enumerate(plan['plan'][95:], 96):
        with open('/tmp/nazo-state-round5-timing.lock', 'a+') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            for suffix in ('.receipt.json', '.stdout.json', '.stderr.txt', '.continuation-attempt.json'):
                assert not (OUT / (row['id'] + suffix)).exists()
            start = utc()
            save(OUT / (row['id'] + '.continuation-attempt.json'), {
                'id': row['id'], 'start_utc': start, 'argv': row['argv'],
                'collector_sha256': sha(__file__), 'original_session_interruption_retained': True,
            })
            begin = time.monotonic_ns()
            try:
                result = subprocess.run(row['argv'], cwd=ROOT, capture_output=True, text=True, timeout=180)
                stdout, stderr, code = result.stdout, result.stderr, result.returncode
            except subprocess.TimeoutExpired as error:
                def decode(value):
                    return value.decode(errors='replace') if isinstance(value, bytes) else (value or '')
                stdout, stderr, code = decode(error.stdout), decode(error.stderr) + '\nCOLLECTOR TIMEOUT\n', 124
            elapsed = time.monotonic_ns() - begin
            (OUT / (row['id'] + '.stdout.json')).write_text(stdout)
            (OUT / (row['id'] + '.stderr.txt')).write_text(stderr)
            receipt = dict(row, start_utc=start, end_utc=utc(), outer_wall_ns=elapsed,
                           returncode=code, stdout_sha256=hashlib.sha256(stdout.encode()).hexdigest(),
                           collector='continue_prepared.py', collector_sha256=sha(__file__),
                           resumed_after_unknown_original_session_exit=True)
            save(OUT / (row['id'] + '.receipt.json'), receipt)
            assert code == 0, f"Failed continuation retained: {row['id']}"
            result_json = json.loads(stdout)
            assert result_json['reuse'] == row['reuse'] and result_json['cycles'] == row['cycles']
        print(json.dumps({'completed': index, 'planned': 100, 'id': row['id'], 'continuation': True}), flush=True)


if __name__ == '__main__':
    main()
