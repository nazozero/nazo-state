#!/usr/bin/env python3
"""Budget-only continuation of an untouched fixed plan; never retry attempted jobs."""
import argparse
import collections
import copy
import datetime
import gzip
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys

import audit_campaign as audit


BUDGET_STOP = 'total budget reached; remaining jobs unrun'
EXTENSION_KIND = 'execution_budget_extension_existing_binary'


def save_new(path, value):
    with path.open('x', encoding='utf-8') as stream:
        json.dump(value, stream, indent=2, sort_keys=True)
        stream.write('\n')


def reference(root, path):
    try:
        return str(path.resolve().relative_to(root))
    except ValueError:
        return str(path.resolve())


def file_ref(root, path):
    return dict(path=reference(root, path), sha256=audit.digest(path))


def check_identity(args):
    plan, build = audit.read_json(args.plan), audit.read_json(args.build_receipt)
    audit.check_plan(plan)
    audit.require(build['plan_sha256'] == audit.digest(args.plan), 'original plan/build identity differs')
    audit.require(build['features'] == [] and build['source_unchanged'] is True, 'invalid original build')
    audit.require(build['rustc'].startswith(plan['compiler']), 'compiler differs')
    for name, wanted in build['source_sha256'].items():
        path = Path(name)
        audit.require(audit.digest(path if path.is_absolute() else args.root / path) == wanted,
                      'frozen source differs: ' + name)
    binary = Path(build['binary']).resolve()
    audit.require(audit.digest(binary) == build['binary_sha256'], 'original ELF differs')
    return plan, build, binary


def validate_segment(folder, jobs, expected_count):
    """Read only finished segments; validate all attempts, never select by timing."""
    receipt = audit.read_json(folder / 'receipt.json')
    audit.require(receipt['expected'] == expected_count, 'segment expected count differs')
    audit.require(receipt['completed'] == len(jobs) and receipt['completed_ids'] == [j['id'] for j in jobs],
                  'segment completion prefix/suffix differs')
    audit.require(receipt['source_changed'] == [] and receipt['binary_unchanged'] is True,
                  'segment source or executable changed')
    audit.require(audit.digest(folder / 'runs.jsonl.gz') == receipt['archive_sha256'], 'segment archive SHA differs')
    audit.require(audit.digest(folder / 'summary.csv') == receipt['summary_sha256'], 'segment CSV SHA differs')
    counts = collections.defaultdict(int, process_minus_worker_cpu_ns=[], minimum_phase_ns=1 << 64)
    raw, rows, attempts = hashlib.sha256(), [], 0
    with gzip.open(folder / 'runs.jsonl.gz', 'rb') as stream:
        for index, line in enumerate(stream):
            raw.update(line)
            audit.require(line.endswith(b'\n') and index < len(jobs), 'incomplete/extra attempted job')
            record, job = json.loads(line), jobs[index]
            audit.require(record['job'] == job, 'attempted job order/definition differs')
            audit.require('error' not in record and record.get('exit_code') == 0 and not record.get('timed_out'),
                          'an attempted job failed; continuation is forbidden')
            audit.require(record['command'][1:] == job['args'], 'attempted argv differs')
            audit.require(hashlib.sha256(record['stdout'].encode()).hexdigest() == record['stdout_sha256'],
                          'attempted stdout SHA differs')
            rows.append(audit.check_row(job, json.loads(record['stdout']), counts))
            attempts += 1
    audit.require(attempts == len(jobs) and raw.hexdigest() == receipt['raw_sha256'],
                  'attempt coverage/raw SHA differs')
    audit.require(receipt['total_completed_operations'] == sum(r['operations'] for r in rows),
                  'segment operation total differs')
    audit.check_csv(folder / 'summary.csv', rows, counts)
    return receipt


def original_prefix(args, plan, build):
    receipt = audit.read_json(args.original / 'receipt.json')
    n = receipt['completed']
    audit.require(type(n) is int and 0 < n < len(plan['jobs']), 'original segment is complete or has no usable prefix')
    stop = dict(id=plan['jobs'][n]['id'], error=BUDGET_STOP)
    audit.require(receipt['complete'] is False and receipt['failures'] == [stop],
                  'only an actual total-budget stop with no attempted failures permits continuation')
    audit.require(receipt['wall_seconds'] >= plan['total_budget_seconds'], 'budget stop precedes declared budget')
    manifest = audit.read_json(args.original / 'manifest.json')
    audit.require(manifest['plan'] == plan and manifest['plan_sha256'] == audit.digest(args.plan),
                  'original segment does not bind the original plan')
    audit.require(manifest['build_receipt_sha256'] == audit.digest(args.build_receipt) and
                  manifest['binary_sha256'] == build['binary_sha256'] and
                  manifest['source_commit'] == build['source_commit'], 'original segment build identity differs')
    validate_segment(args.original, plan['jobs'][:n], len(plan['jobs']))
    return n, receipt


def suffix_plan(plan, n, extra_seconds):
    suffix = copy.deepcopy(plan)
    suffix['jobs'] = plan['jobs'][n:]
    suffix['total_processes'] = len(suffix['jobs'])
    suffix['total_operations'] = sum(int(j['args'][4]) * int(j['args'][5]) for j in suffix['jobs'])
    suffix['total_budget_seconds'] = extra_seconds
    suffix['execution_extension'] = dict(kind=EXTENSION_KIND, original_total_processes=plan['total_processes'],
                                        original_total_operations=plan['total_operations'], first_unattempted_index=n,
                                        original_budget_seconds=plan['total_budget_seconds'])
    return suffix


def segment_ref(root, folder):
    return dict(directory=reference(root, folder), receipt=audit.read_json(folder / 'receipt.json'),
                receipt_sha256=audit.digest(folder / 'receipt.json'),
                manifest_sha256=audit.digest(folder / 'manifest.json'),
                archive_sha256=audit.digest(folder / 'runs.jsonl.gz'),
                summary_sha256=audit.digest(folder / 'summary.csv'))


def run_remaining(args):
    plan, build, binary = check_identity(args)
    n, original = original_prefix(args, plan, build)
    audit.require(type(args.additional_budget_seconds) is int and args.additional_budget_seconds > 0,
                  'additional execution budget must be positive')
    args.remainder.mkdir(parents=False, exist_ok=False)
    remaining_path = args.remainder / 'remaining-plan.json'
    binding_path = args.remainder / 'existing-binary-binding.json'
    save_new(remaining_path, suffix_plan(plan, n, args.additional_budget_seconds))
    binding = {name: build[name] for name in ('source_commit', 'source_sha256', 'binary', 'binary_sha256',
                                             'features', 'rustc')}
    binding.update(kind=EXTENSION_KIND, not_a_build=True, original_build_receipt=file_ref(args.root, args.build_receipt),
                   original_plan=file_ref(args.root, args.plan), plan_sha256=audit.digest(remaining_path))
    save_new(binding_path, binding)
    extension = dict(schema=1, kind=EXTENSION_KIND, created_at_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                     original_plan=file_ref(args.root, args.plan),
                     original_build_receipt=file_ref(args.root, args.build_receipt),
                     original_segment=segment_ref(args.root, args.original),
                     original_budget_seconds=plan['total_budget_seconds'],
                     additional_budget_seconds=args.additional_budget_seconds,
                     preserved_budget_stop=original['failures'][0],
                     already_attempted_ids=[j['id'] for j in plan['jobs'][:n]],
                     remaining_ids=[j['id'] for j in plan['jobs'][n:]],
                     remaining_plan=file_ref(args.root, remaining_path),
                     existing_binary_binding=file_ref(args.root, binding_path),
                     source_commit=build['source_commit'], binary_sha256=build['binary_sha256'],
                     not_a_rebuild=True, scientific_configuration_unchanged=True,
                     no_attempted_job_reexecuted=True, continuation_script_sha256=audit.digest(__file__))
    save_new(args.remainder / 'runtime-extension.json', extension)
    command = [sys.executable, str(args.root / 'research/33-full-engine-round8/scripts/run_campaign.py'),
               '--binary', str(binary), '--build-receipt', str(binding_path),
               '--plan', str(remaining_path), '--out', str(args.remainder)]
    print(json.dumps(dict(action='running_unattempted_suffix', prefix_count=n,
                          remaining_count=len(plan['jobs']) - n, additional_budget_seconds=args.additional_budget_seconds)), flush=True)
    before = datetime.datetime.now(datetime.timezone.utc).isoformat()
    result = subprocess.run(command, cwd=args.root, check=False)
    save_new(args.remainder / 'continuation-exit.json', dict(command=command, started_at_utc=before,
              ended_at_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(), returncode=result.returncode,
              not_a_rebuild=True, rerun_permitted=False))
    return result.returncode if result.returncode >= 0 else 1


def merge_segments(args):
    plan, build, _ = check_identity(args)
    n, original = original_prefix(args, plan, build)
    extension_path = args.remainder / 'runtime-extension.json'
    extension = audit.read_json(extension_path)
    audit.require(extension['kind'] == EXTENSION_KIND and extension['not_a_rebuild'] is True,
                  'not an explicit existing-binary budget extension')
    audit.require(extension['original_segment'] == segment_ref(args.root, args.original), 'original segment changed')
    audit.require(extension['original_plan'] == file_ref(args.root, args.plan) and
                  extension['original_build_receipt'] == file_ref(args.root, args.build_receipt), 'extension origin differs')
    remaining_path, binding_path = args.remainder / 'remaining-plan.json', args.remainder / 'existing-binary-binding.json'
    audit.require(extension['remaining_plan'] == file_ref(args.root, remaining_path) and
                  extension['existing_binary_binding'] == file_ref(args.root, binding_path), 'extension input changed')
    remaining = audit.read_json(remaining_path)
    audit.require(remaining == suffix_plan(plan, n, extension['additional_budget_seconds']), 'suffix plan differs')
    audit.require(extension['already_attempted_ids'] == [j['id'] for j in plan['jobs'][:n]] and
                  extension['remaining_ids'] == [j['id'] for j in plan['jobs'][n:]], 'extension partition differs')
    binding = audit.read_json(binding_path)
    for name in ('source_commit', 'source_sha256', 'binary', 'binary_sha256', 'features', 'rustc'):
        audit.require(binding[name] == build[name], 'derived binding changed original build: ' + name)
    audit.require(binding['kind'] == EXTENSION_KIND and binding['not_a_build'] is True and
                  binding['original_build_receipt'] == file_ref(args.root, args.build_receipt) and
                  binding['original_plan'] == file_ref(args.root, args.plan) and
                  binding['plan_sha256'] == audit.digest(remaining_path), 'derived binding is not an original-build reference')
    manifest = audit.read_json(args.remainder / 'manifest.json')
    audit.require(manifest['plan'] == remaining and manifest['plan_sha256'] == audit.digest(remaining_path) and
                  manifest['build_receipt_sha256'] == audit.digest(binding_path) and
                  manifest['binary_sha256'] == build['binary_sha256'] and manifest['source_commit'] == build['source_commit'],
                  'remainder manifest identity differs')
    rest = validate_segment(args.remainder, plan['jobs'][n:], len(plan['jobs']) - n)
    audit.require(rest['complete'] is True and rest['failures'] == [], 'remainder did not complete cleanly')
    audit.require(audit.read_json(args.remainder / 'continuation-exit.json')['returncode'] == 0, 'runner exit was not successful')
    args.union.mkdir(parents=False, exist_ok=False)
    archive = args.union / 'runs.jsonl.gz'
    # Concatenate unchanged gzip members: every original JSONL byte remains intact.
    with archive.open('xb') as output:
        for folder in (args.original, args.remainder):
            with (folder / 'runs.jsonl.gz').open('rb') as source:
                shutil.copyfileobj(source, output)
    first, second = [(folder / 'summary.csv').read_bytes() for folder in (args.original, args.remainder)]
    audit.require(first.split(b'\n', 1)[0] == second.split(b'\n', 1)[0], 'segment CSV headers differ')
    with (args.union / 'summary.csv').open('xb') as output:
        output.write(first)
        output.write(second.split(b'\n', 1)[1])
    raw = hashlib.sha256()
    with gzip.open(archive, 'rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            raw.update(block)
    segments = [segment_ref(args.root, folder) for folder in (args.original, args.remainder)]
    save_new(args.union / 'manifest.json', dict(kind='budget_extension_union', plan=plan,
             plan_sha256=audit.digest(args.plan), build_receipt_sha256=audit.digest(args.build_receipt),
             binary_sha256=build['binary_sha256'], source_commit=build['source_commit'], segments=segments,
             runtime_extension=file_ref(args.root, extension_path)))
    receipt = dict(kind='budget_extension_union', expected=len(plan['jobs']), completed=len(plan['jobs']),
                   completed_ids=[j['id'] for j in plan['jobs']], failures=[], source_changed=[], binary_unchanged=True,
                   raw_sha256=raw.hexdigest(), archive_sha256=audit.digest(archive),
                   summary_sha256=audit.digest(args.union / 'summary.csv'),
                   wall_seconds=original['wall_seconds'] + rest['wall_seconds'],
                   wall_seconds_scope='sum of segment runner intervals; excludes the between-segment gap',
                   total_completed_operations=plan['total_operations'], complete=True,
                   execution_budget_extended=True, original_budget_seconds=plan['total_budget_seconds'],
                   additional_budget_seconds=extension['additional_budget_seconds'],
                   preserved_segment_stop_events=[original['failures'][0]],
                   initial_segment_complete=False, runtime_extension_sha256=audit.digest(extension_path),
                   segment_receipt_sha256=[s['receipt_sha256'] for s in segments])
    save_new(args.union / 'receipt.json', receipt)
    print(json.dumps(dict(action='created_union_without_reexecuting_jobs', union=str(args.union),
                          complete=True, original_budget_stop_preserved=True, processes=len(plan['jobs'])), indent=2))
    return 0


def main():
    root = Path(__file__).resolve().parents[3]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=('run', 'merge'))
    parser.add_argument('--root', type=Path, default=root)
    parser.add_argument('--plan', type=Path, default=root / 'research/33-full-engine-round8/PLAN.json')
    parser.add_argument('--build-receipt', type=Path, default=root / 'research/33-full-engine-round8/audit/BUILD_normal.json')
    parser.add_argument('--original', type=Path, default=root / 'research/33-full-engine-round8/results/campaign')
    parser.add_argument('--remainder', type=Path, default=root / 'research/33-full-engine-round8/results/remainder')
    parser.add_argument('--union', type=Path, default=root / 'research/33-full-engine-round8/results/union')
    parser.add_argument('--additional-budget-seconds', type=int, default=1800)
    args = parser.parse_args()
    for name in ('root', 'plan', 'build_receipt', 'original', 'remainder', 'union'):
        setattr(args, name, getattr(args, name).resolve())
    try:
        audit.require(len({args.original, args.remainder, args.union}) == 3, 'segment/output directories must differ')
        code = run_remaining(args) if args.action == 'run' else merge_segments(args)
    except (audit.AuditError, OSError, EOFError, KeyError, TypeError, ValueError) as error:
        print(json.dumps(dict(status='refused_or_failed', action=args.action, error=str(error))), file=sys.stderr)
        code = 1
    raise SystemExit(code)


if __name__ == '__main__':
    main()
