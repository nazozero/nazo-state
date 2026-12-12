#!/usr/bin/env python3
"""One origin consumption, missing P links, first N build, then ordinary screen."""
import argparse
import os
from pathlib import Path
import sys
import time
from types import SimpleNamespace

import common as c
from build import ResumeBuild
import ordinary
import verify


def run(args):
    cfg = c.approve(c.read(args.review))
    started = time.monotonic()
    output,work,origin = args.output.resolve(),args.work.resolve(),args.origin.resolve()
    c.require(not output.exists() and not work.exists()
              and not output.is_relative_to(work) and not work.is_relative_to(output)
              and not output.is_relative_to(origin) and not work.is_relative_to(origin)
              and not origin.is_relative_to(output) and not origin.is_relative_to(work), 'resume output/work/origin namespaces overlap')
    output.mkdir(parents=True)
    work.mkdir(parents=True)
    state = dict(status='running',stage='resume-inputs',performance_accepted=False,baseline_rebuilt=False,timing_windows=0)
    c.save(output/'status.json',state)
    builder = None
    try:
        with c.stock.owner_signals.Guard() as guard, c.stock.heavy_lock(args.lock_path,args.expected_lock_inode) as lock:
            build_args = SimpleNamespace(**vars(args))
            build_args.output,build_args.work = output/'build',work/'build'
            build_args.build_jobs = cfg['build_jobs']
            build_args.budget_seconds = cfg['build_budget_seconds']
            build_args.comparison = 'paired-commands-request'
            build_args.owner_signals,build_args.lock_identity = guard,lock
            builder = ResumeBuild(build_args)
            builder.run()
            guard.deliver()
            _,receipt,runtime = verify.verified_payload(build_args.output,origin,args.review)
            qualification = dict(schema='pr158-typed-resume-machine-qualification-v1',
                status='PASS_FOR_DESCRIPTIVE_MEASUREMENT',receipt_sha256=c.digest(build_args.output/'receipt.json'),
                baseline_product_rebuilt=False,old_P_producer_preserved=True,
                fresh_candidate=True,same_runtime_cache_exacts=4,
                binaries={role:{kind:item['sha256'] for kind,item in m['binaries'].items()} for role,m in runtime.items()},
                performance_accepted=False)
            c.save(output/'machine-qualification.json',qualification)
            # Preserve the original 300-minute build budget and full one-hour
            # ordinary budget. Never start timing if the same-job envelope
            # cannot leave the whole original measurement budget available.
            c.require(time.monotonic()-started <= 19800-cfg['measurement_budget_seconds'],
                      'same-job soft budget cannot fit a complete original ordinary phase')
            measure_args = SimpleNamespace(payload=build_args.output,origin=origin,review=args.review,
                output=output/'measurements',work=work/'measurements',owner_signals=guard,lock_identity=lock)
            state.update(stage='ordinary15',timing_windows=None,source_receipt_sha256=qualification['receipt_sha256'])
            c.save(output/'status.json',state)
            ordinary.measure(measure_args)
            guard.deliver()
            result = c.read(measure_args.output/'result.json')
            state.update(status=result['status'],stage='measure-complete',observed_rows=result['observed_rows'],
                         timing_windows=sum(result['observed_rows'].values()),
                         performance_accepted=False,finished_utc=c.stock.framework.utc())
            c.save(output/'status.json',state)
            return 0
    except BaseException as error:
        state.update(status='HOLD',failure=repr(error),finished_utc=c.stock.framework.utc())
        if builder is not None and not (output/'build/receipt.json').exists():
            builder.state.update(status='HOLD_RESUME_BUILD_FAILED',failure=repr(error),timing_windows=0,performance_accepted=False)
            c.save(builder.output/'status.json',builder.state)
        c.save(output/'status.json',state)
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='mode',required=True)
    preflight = sub.add_parser('preflight')
    preflight.add_argument('--review',type=Path,required=True)
    command = sub.add_parser('run')
    for name in ('origin','origin-artifact-metadata','origin-run-metadata','review','output','work','lock-path'):
        command.add_argument('--'+name,type=Path,required=True)
    command.add_argument('--expected-lock-inode',type=int)
    child = sub.add_parser('_measure-child')
    child.add_argument('--plan',type=Path,required=True)
    child.add_argument('--expected-plan-sha256',required=True)
    args = parser.parse_args()
    if args.mode == '_measure-child':
        return ordinary.measure_child(args.plan.resolve(),args.expected_plan_sha256)
    if args.mode == 'preflight':
        cfg = c.approve(c.read(args.review))
        c.require(os.environ.get('GITHUB_RUN_ATTEMPT','1') == '1', 'do not rerun this first-screen job')
        if 'GITHUB_OUTPUT' in os.environ:
            with Path(os.environ['GITHUB_OUTPUT']).open('a') as stream:
                for key,value in [('run_id',cfg['origin']['run_id']),('artifact_id',cfg['origin']['artifact_id'])]:
                    print(str(key)+'='+str(value),file=stream)
        return 0
    return run(args)


if __name__ == '__main__':
    raise SystemExit(main())
