#!/usr/bin/env python3
"""Freeze source-bound diagnostic inputs; never starts a workload."""
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
ROUND = HERE.parent


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def freeze():
    c2 = json.loads((ROUND / 'unlock-order/PLAN.json').read_text())
    assert sha(ROUND / 'unlock-order/PLAN.json') == '027f15c32ef1857638931bbe53ad5e52e1af8f5338c2edb5fcb2044370b8be91'
    selected = ('pair-scalar-hot8', 'pair-vec64-hot', 'pair-vec64-shard',
                'pair-vec64-disjoint', 'pair-inline4096-hot')
    by_name = {case['name']: case for case in c2['cases']}
    cases = [dict(by_name[name]) for name in selected]
    c1 = json.loads((ROUND / 'PLAN.json').read_text())
    point = dict(next(case for case in c1['cases'] if case['name'] == 'point-hotread'))
    point['backends'] = ['baseline']
    cases.append(point)
    jobs = []
    for index, case in enumerate(cases):
        backends = case['backends']
        offset = index % len(backends)
        for backend in backends[offset:] + backends[:offset]:
            jobs.append({'id': f'{len(jobs):03}', 'case': case['name'], 'backend': backend,
                         'attempt': 0, 'repeat': 0, 'phase': 'throughput',
                         'diagnostic_kind': 'phase-boundary-schedstat',
                         'args': [case['mode'], backend, case['operation'], case['pattern'],
                                  str(case['threads']), str(case['ops']), str(case['read_percent']),
                                  str(case['bytes']), 'throughput', str(case['keys']),
                                  str(case['shards']), case['payload']]})
    sources = [HERE / 'harness/Cargo.toml', HERE / 'harness/Cargo.lock',
               HERE / 'harness/rust-toolchain.toml', HERE / 'harness/src/main.rs',
               HERE / 'harness/src/scheduler.rs', ROUND / 'unlock-order/engine/Cargo.toml',
               ROUND / 'unlock-order/engine/src/lib.rs', ROUND / 'unlock-order/engine/src/store.rs',
               ROUND / 'unlock-order/harness/src/baseline.rs', ROUND / 'unlock-order/harness/src/retirement.rs',
               ROUND / 'unlock-order/harness/src/phases.rs']
    plan = {
        'schema': 1, 'purpose': 'separate phase-boundary schedstat and callback diagnostic; no normal timing claim',
        'source_checkpoint_parent': '1704eff06ff0c0e5034d3de834fe76cc67cfbb3b',
        'source_checkpoint_scope': 'Admitted C2 referenced inputs; new scheduler main and sampler are separate prepared files.',
        'compiler': 'rustc 1.100.0 (0ef1bc386 2026-11-09)', 'features': ['phases'],
        'source_sha256': {str(path.relative_to(REPO)): sha(path) for path in sources},
        'parent_c2_plan_sha256': sha(ROUND / 'unlock-order/PLAN.json'),
        'parent_c1_plan_sha256': sha(ROUND / 'PLAN.json'),
        'cases': cases, 'case_count': len(cases), 'repeat_count': 1,
        'total_processes': len(jobs),
        'total_operations': sum(case['threads'] * case['ops'] * len(case['backends']) for case in cases),
        'per_process_timeout_seconds': 90, 'total_active_budget_seconds': 1440,
        'shared_timing_lock': '/tmp/nazo-state-round5-timing.lock',
        'lock_scope': 'Each complete diagnostic child lifecycle from setup through final Drop; common lock wait is outside active budget.',
        'ordering': 'Fixed case order with cyclic three-backend rotations; final baseline-only point-read negative control. One attempt each.',
        'selection': 'All 16 outcomes, failures and timeouts retained. No automatic retries or outcome-driven replacement.',
        'sampling': 'Unchanged every-1024th-operation callback sample and top64 joint samples per role; two new schedstat boundary reads per worker.',
        'interpretation': 'Aggregate guest-exposed scheduler counters; read windows may differ from counter accounting windows. No exact blocked residual or per-tail scheduler attribution.',
        'formal_panel_authorization': 'Parent review required; author build/admission script does not execute these jobs.',
        'jobs': jobs,
    }
    assert len(jobs) == 16 and plan['total_operations'] == 23_600_000
    (HERE / 'PLAN.json').write_text(json.dumps(plan, indent=2) + '\n')
    return plan


if __name__ == '__main__':
    plan = freeze()
    print(json.dumps({'plan_sha256': sha(HERE / 'PLAN.json'),
                      'processes': len(plan['jobs']), 'operations': plan['total_operations']}))
