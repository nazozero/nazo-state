#!/usr/bin/env python3
"""Finite, one-shot dependency queue for the two predeclared diagnostic panels.

Waits for the already-running normal controllers; never starts/resumes them.
The frozen run_locked_plan.py owns every diagnostic child and common flock.
"""
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[3]
ROUND = ROOT / 'research/33-full-engine-round8'
RUNNER = ROUND / 'scripts/run_locked_plan.py'
RUNNER_SHA = 'a197177e30dd2880bc4617400a93df91f2b94d50f9290aef14c6e942d8bbf7aa'
GATES = (Path('/tmp/nazo-p8-io-suffix-9a14c82de1a3/receipt.json'),
         Path('/tmp/nazo-p8-c2-9a14c82de1a3/receipt.json'))
PANELS = (
    ('callback', ROUND / 'DIAGNOSTIC_PLAN.json', ROUND / 'audit/BUILD_phases.json',
     Path('/tmp/nazo-p8-phases-9a14c82de1a3'),
     'c0d76aead5ecc0a45300093e204bc58deac616d2069932a104c4060c35755e7d'),
    ('scheduler', ROUND / 'scheduler-diagnostic/PLAN.json',
     ROUND / 'scheduler-diagnostic/validation/BUILD_TEST_RECEIPT.json',
     Path('/tmp/nazo-p8-scheduler-9a14c82de1a3'),
     'e8cf13c0583db81e702bf7d7065e23dff81cad59125a0984806ffdc6987b18b9'),
)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    affinity = set(os.sched_getaffinity(0))
    assert set(range(9)) <= affinity
    os.sched_setaffinity(0, {0})
    assert sha(RUNNER) == RUNNER_SHA
    assert all(sha(plan) == wanted and not out.exists() for _, plan, _, out, wanted in PANELS)
    review_path = ROUND / 'audit/SCHEDULER_STATIC_REVIEW.json'
    review = json.loads(review_path.read_text())
    assert review['status'] == 'passed_frozen_source_and_build_review' and review['blockers'] == []
    assert sha(ROUND / 'scheduler-diagnostic/validation/BUILD_TEST_RECEIPT.json') == review['build_receipt_sha256']
    start = dict(kind='finite_diagnostic_queue', created_utc=datetime.now(timezone.utc).isoformat(),
                 controller_sha256=sha(Path(__file__)), runner_sha256=RUNNER_SHA,
                 normal_gates=[str(p) for p in GATES], normal_jobs_never_started_here=True,
                 source_review_sha256=sha(review_path), parent_execution_decision='admitted after independent review',
                 child_initial_affinity=sorted(affinity), panels=[dict(name=n, plan=str(p), plan_sha256=h,
                   build_receipt=str(b), build_receipt_sha256=sha(b), output=str(o)) for n, p, b, o, h in PANELS])
    with (ROUND / 'audit/DIAGNOSTIC_QUEUE_START.json').open('x') as output:
        json.dump(start, output, indent=2)
        output.write('\n')
    print(json.dumps(dict(event='waiting_for_existing_normal_receipts', paths=[str(p) for p in GATES])), flush=True)
    while not all(p.exists() for p in GATES):
        time.sleep(20)
    suffix, normal = [json.loads(p.read_text()) for p in GATES]
    assert suffix['complete'] and suffix['completed_ids'] == [f'{i:03}' for i in range(165, 282)]
    assert suffix['source_unchanged'] and suffix['binary_unchanged'] and suffix['failures'] == []
    assert suffix['original_unavailable_ids'] == ['164'] and suffix['measurements_complete_for_original_plan'] is False
    assert normal['complete'] and normal['completed'] == 144 and normal['failures'] == []
    for name, plan, build, out, wanted in PANELS:
        assert sha(RUNNER) == RUNNER_SHA and sha(plan) == wanted
        command = ['python3', str(RUNNER), '--plan', str(plan), '--build-receipt', str(build),
                   '--out', str(out), '--diagnostic', '--gate-receipt', str(GATES[1])]
        print(json.dumps(dict(event='starting_frozen_diagnostic', name=name, command=command)), flush=True)
        result = subprocess.run(command, cwd=ROOT, preexec_fn=lambda: os.sched_setaffinity(0, affinity))
        if result.returncode:
            raise SystemExit(result.returncode)
        assert json.loads((out / 'receipt.json').read_text())['complete']
    print(json.dumps(dict(event='both_diagnostic_panels_complete', completed_utc=datetime.now(timezone.utc).isoformat())), flush=True)


if __name__ == '__main__':
    main()
