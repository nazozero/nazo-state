"""Run one fixed-arrival strict arm. Print a compact receipt after validating the raw JSON."""
import argparse
import csv
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('binary', type=Path)
    p.add_argument('engine', choices=['nazo-durable','kevy-durable'])
    p.add_argument('cohort', choices=['drained','continuous'])
    p.add_argument('directory', type=Path, help='new path on the selected mount')
    p.add_argument('--rate', type=int, required=True)
    p.add_argument('--duration-ms', type=int, required=True)
    p.add_argument('--warmup-ms', type=int, default=1000)
    p.add_argument('--seed', type=int, default=0x7130)
    p.add_argument('--keys', type=int, default=1024)
    p.add_argument('--cpus', help='four allowed worker CPUs, comma-separated')
    p.add_argument('--raw', type=Path, help='optional new path for full raw JSON')
    p.add_argument('--trace', type=Path, help='fresh path for complete diagnostic CSV, separate from ranking')
    args = p.parse_args()
    binary = args.binary.resolve(strict=True)
    out = args.directory.resolve()
    allowed = os.sched_getaffinity(0)
    cpus = sorted(allowed)[:4] if not args.cpus else list(map(int, args.cpus.split(',')))
    warm = (args.warmup_ms * args.rate + 999) // 1000
    total = ((args.warmup_ms + args.duration_ms) * args.rate + 999) // 1000
    expected = total - warm
    if len(set(cpus)) != 4 or len(cpus) != 4 or not set(cpus) <= allowed:
        p.error('four distinct CPUs within the current affinity are required')
    if min(args.warmup_ms,args.rate,args.duration_ms) <= 0 or min(warm,expected,args.keys) < 4:
        p.error('each of four workers needs at least one job in each cohort and one owned key')
    if out.exists() or (args.raw and args.raw.exists()):
        p.error('use fresh output paths')
    env = dict(os.environ)
    env.pop('CAUSAL_WARM_FENCE', None)
    if args.cohort == 'drained':
        env['CAUSAL_WARM_FENCE'] = '1'
    cmd = [str(binary),'--engine',args.engine,'--work','write','--workers','4',
           '--keys',str(args.keys),'--shards','256','--value-bytes','4096',
           '--worker-cpus',','.join(map(str,cpus)),'--rate',str(args.rate),
           '--duration-ms',str(args.duration_ms),'--warmup-ms',str(args.warmup_ms),
           '--seed',str(args.seed),'--durable-dir',str(out)]
    if args.trace:
        cmd.extend(['--trace-file', str(args.trace), '--trace-max-records', str(total)])
    with open('/tmp/nazo-state-round5-timing.lock','a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if out.exists():
            p.error('durability path became occupied')
        raw = subprocess.check_output(cmd, env=env)
    if args.raw:
        with args.raw.open('xb') as stream:
            stream.write(raw)
    r = json.loads(raw)
    m = r['metrics']
    if not (r['semantic_checks_pass'] and r['fenced'] == (args.cohort == 'drained')
            and r['expected_warmup_offered'] == warm and r['expected_offered'] == expected
            and m['offered'] == m['completed'] == m['writes'] == expected
            and m['errors'] == r['warmup_errors'] == r['final_payload_errors'] == r['reopened_payload_errors'] == 0
            and r['online_and_reopened_keys_each'] == args.keys):
        raise ValueError('incomplete schedule or final state/oracle failure')
    brackets = r['cpu_sample_brackets']
    before, after = brackets['process_before'], brackets['process_after']
    cpu_ok = (r['warmup_backlog_ns'] == 0 and
              ((before['start_ns'] >= -1000000 and brackets['server_before']['end_ns'] <= 0)
               if r['fenced'] else before['start_ns'] <= 1000000))
    if r['fenced'] and r['arrival_shift_ns'] == 0:
        raise ValueError('fenced measured cohort started early or schedule shift was lost')
    if r['cpu_accounting_qualified'] != cpu_ok or after['start_ns'] < before['end_ns']:
        raise ValueError('CPU bracket inconsistency')
    if r['request_drain_ns'] and after['start_ns'] < args.duration_ms*1000000+r['request_drain_ns']:
        raise ValueError('CPU accounting stopped before drain')
    measured_origin = None
    if args.trace:
        first_origins = {}
        rows = 0
        with args.trace.open() as source:
            for record in csv.DictReader(source):
                rows += 1
                job = int(record['job'])
                w = int(record['worker'])
                measured = record['measured'] == '1'
                shift = r['arrival_shift_ns'] if measured else 0
                if measured != (job >= warm) or int(record['arrival_ns']) != (job*10**9)//args.rate + shift:
                    raise ValueError('observed trace arrival failed independent schedule replay')
                if measured and w not in first_origins:
                    # Independent timestamps of the same API start, one relative to run origin,
                    # the other relative to the controller's actual measured origin.
                    first_origins[w] = int(record['api_start_ns']) - r['worker_first_measured_start_ns'][w]
        target_origin = args.warmup_ms*1000000 + r['arrival_shift_ns']
        if rows != total or len(first_origins) != 4 or set(first_origins.values()) != {target_origin}:
            raise ValueError('trace schedule differs from actual measured origin')
        measured_origin = target_origin
    latency = {}
    for field in ('arrival_to_start','start_to_finish','arrival_to_finish'):
        h = m[field]
        if h['samples'] != expected or (h['p999_ns'] is not None) != (expected >= 100000):
            raise ValueError('latency qualification or sample count mismatch')
        latency[field] = {k:h[k] for k in ('samples','p95_ns','p99_ns','p999_ns')}
    mount = subprocess.check_output(['findmnt','-n','-T',out,'-o','SOURCE,FSTYPE'],text=True).strip()
    summary = dict(engine=args.engine,cohort=args.cohort,rate=args.rate,keys=args.keys,seed=args.seed,
                   cpus=cpus,duration_ms=args.duration_ms,warmup_ms=args.warmup_ms,
                   nominal_warmup_backlog_ns=r['nominal_warmup_backlog_ns'],
                   warmup_backlog_ns=r['warmup_backlog_ns'],arrival_shift_ns=r['arrival_shift_ns'],
                   mount=mount,verified_trace_measured_origin_ns=measured_origin,warmup_jobs=warm,offered=expected,completed=m['completed'],
                   completed_before_deadline=m['completed_within_measurement_deadline'],
                   request_drain_ns=r['request_drain_ns'],errors=0,online_errors=0,reopen_errors=0,
                   checked_keys_per_oracle=args.keys,oracle_alternate_keys=r['oracle_alternate_keys'],cpu_qualified=cpu_ok,
                   process_cpu_ns_per_completion=r['process_cpu_ns_per_completed'] if cpu_ok else None,
                   cpu_brackets=brackets,latency=latency,binary_sha256=hashlib.file_digest(binary.open('rb'),'sha256').hexdigest(),
                   raw_sha256=hashlib.sha256(raw).hexdigest())
    print(json.dumps(summary,indent=2))


if __name__ == '__main__':
    main()
