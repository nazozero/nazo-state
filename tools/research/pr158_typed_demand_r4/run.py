#!/usr/bin/env python3
"""Consume the reviewed immutable mixed producer and original P namespaces; no Rust/Cargo/product build entry."""
import argparse
import os
from pathlib import Path
import shutil
import sys
import time
from types import SimpleNamespace

import common as c
import audit
import cpu
import qualification


def execute(args):
    config = c.config(execution=True)
    started_ns = time.monotonic_ns()
    output, work = args.output.resolve(), args.work.resolve()
    c.require(not output.exists() and not work.exists()
              and not output.is_relative_to(work) and not work.is_relative_to(output), 'fresh nonoverlapping D12 directories required')
    c.require(not any(path.is_relative_to(root) for path in (output,work)
                      for root in (c.HERE,c.STOCK,c.RESUME,args.payload.resolve(),args.origin.resolve())), 'D12 output/work overlaps immutable inputs')
    c.require(not any(args.review.resolve().is_relative_to(root) for root in (c.HERE,c.STOCK,c.RESUME)),
              'actual D12 review must be outside the frozen helper inputs')
    output.mkdir(parents=True)
    work.mkdir(parents=True)
    storage = work/'storage'
    storage.mkdir()
    state = dict(schema='pr158-typed-demand-r4-status-v1', status='HOLD', stage='input-review',
                 performance_accepted=False, product_builds=0, completed_phases=[])
    c.save(output/'status.json', state)
    plan = None
    try:
        with c.stock.heavy_lock(args.lock, args.expected_lock_inode) as lock, c.stock.owner_signals.Guard() as guard:
            initial = c.inputs()
            shutil.copy2(args.review, output/'review.json')
            proof = qualification.qualify(args.payload, args.origin, output/'review.json')
            c.save(output/'qualification.json', proof)
            topology = cpu.guest_cpu_topology(sorted(os.sched_getaffinity(0)))
            cpu.require_guest_partition(topology)
            c.require(shutil.disk_usage(work).free >= config['minimum_free_bytes'], 'original 8 GiB demand storage headroom is unavailable')
            environment = {key:value for key,value in os.environ.items() if key in c.stock.DRIVER_OS_ENV}
            plan = dict(schema='pr158-typed-demand-r4-execution-v1', config=config,
                started_ns=started_ns, deadline_ns=started_ns+config['global_budget_seconds']*1_000_000_000,
                controller_root=str(c.HERE), python_executable=sys.executable,
                controller_inputs=initial, stock_controller_inputs=c.stock.input_identities(),
                resume_controller_inputs=c.resume_common.inputs(),
                qualification_sha256=c.digest(output/'qualification.json'), method_protocol_sha256=c.original.PROTOCOL_SHA256,
                cpu_topology=topology, cpu_topology_sha256=c.canonical(topology),
                output=str(output), work=str(work), storage=str(storage), driver_environment=environment,
                directories={name:c.stock.directory_identity(path) for name,path in
                             [('output',output),('work',work),('storage',storage)]},
                owner=dict(pid=os.getpid(), start_ticks=c.stock.start_ticks(os.getpid())), lock=lock,
                performance_accepted=False)
            c.require(c.inputs() == initial, 'D12 inputs changed during source qualification')
            c.save(output/'plan.json', plan)
            plan_sha = c.digest(output/'plan.json')
            command_owner = SimpleNamespace(output=output, work=work, env=environment, environment=environment,
                sequence=0, measuring=True, started=started_ns/1_000_000_000,
                args=SimpleNamespace(budget_seconds=config['global_budget_seconds']))
            command_owner.remaining = lambda:c.stock.framework.Study.remaining(command_owner)
            for phase in ('SMOKE','AA','AB'):
                guard.deliver()
                command_owner.remaining()
                if phase == 'AB':
                    # Reconstruct the actual AA and smoke before authorizing any
                    # AB process, without accepting a previously stored flag.
                    aa = audit.compare(output, ['AA'], 'aa-pre-ab-reaudit')
                    c.save(output/'aa-pre-ab-reaudit.json', aa)
                    c.require(aa['valid'], 'D12 AA evidence is invalid')
                    if not aa['aa_gate']['ab_allowed']:
                        state.update(status='HOLD_AA_QUALITY', stage='complete-no-ab')
                        break
                state.update(status='running', stage=c.panel_name(phase))
                c.save(output/'status.json', state)
                command = c.panel_command(output/'plan.json', plan_sha, phase, c.HERE)
                c.stock.owner_signals.command(command_owner, guard, c.stock.framework,
                    c.panel_name(phase)+'-panel', command, cwd=work)
                if phase == 'SMOKE':
                    report = audit.audit_smoke(output/'demand-smoke', c.protocol())
                    c.save(output/'smoke-analysis.json', report)
                    c.require(report['valid'] and report['cells'] == 24, 'D12 contract smoke failed')
                else:
                    report = audit.compare(output, ['AA'] if phase == 'AA' else ['AA','AB'],
                                           'aa-analysis' if phase == 'AA' else 'comparison')
                    c.save(output/('aa-analysis.json' if phase == 'AA' else 'comparison.json'), report)
                    c.require(report['valid'], 'D12 panel evidence failed the unchanged validators')
                state['completed_phases'].append(phase)
                c.require(c.inputs() == initial and c.digest(output/'plan.json') == plan_sha, 'D12 frozen inputs changed')
                if phase == 'AA' and not report['aa_gate']['ab_allowed']:
                    state.update(status='HOLD_AA_QUALITY', stage='complete-no-ab')
                    break
            c.require(qualification.qualify(args.payload, args.origin, output/'review.json') == proof, 'D12 source/ELF qualification changed during study')
            guard.deliver()
            command_owner.remaining()
            if state['completed_phases'] == ['SMOKE','AA','AB']:
                state.update(status='COMPLETE_DESCRIPTIVE_ONLY', stage='measure-complete')
            state.update(finished_ns=time.monotonic_ns(), all_owned_commands_quiescent=True)
            c.save(output/'status.json', state)
            return 0
    except BaseException as error:
        state.update(status='HOLD', error=repr(error), finished_ns=time.monotonic_ns())
        c.save(output/'status.json', state)
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--payload', type=Path, required=True)
    parser.add_argument('--origin', type=Path, required=True)
    parser.add_argument('--review', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--work', type=Path, required=True)
    parser.add_argument('--lock', type=Path, required=True)
    parser.add_argument('--expected-lock-inode', type=int)
    return execute(parser.parse_args())


if __name__ == '__main__':
    raise SystemExit(main())
