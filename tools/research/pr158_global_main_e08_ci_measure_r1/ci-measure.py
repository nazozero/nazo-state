"""One ordinary CI host, exact full-default main/e08 normal artifacts; no compilation."""
import argparse
import copy
import json
import os
from pathlib import Path
import platform
import random
import shutil
from statistics import median
import signal
import subprocess
import sys
import time

from artifact_import import (builder_common, identity, import_product, localize_role,
                             products_with_pins, read, require, save, sha)
from owned_runner import run_owned
from verify_ordinary import verify_panel as verify_ordinary

HERE = Path(__file__).resolve().parent

def capture_host():
    allowed = sorted(os.sched_getaffinity(0))
    require(len(allowed) >= 2, 'need at least two allowed logical CPUs')
    split = max(1, len(allowed) // 2)
    service, clients = allowed[:split], allowed[split:]
    require(clients and not set(service) & set(clients), 'service/client masks are not disjoint')
    host = dict(uname=platform.uname()._asdict(), os_release=Path('/etc/os-release').read_text(),
        glibc=platform.libc_ver(), allowed_affinity=allowed, service_cpus=service, client_cpus=clients,
        topology={str(cpu): {name: (Path(f'/sys/devices/system/cpu/cpu{cpu}/topology') / name).read_text().strip()
                  for name in ('core_id', 'physical_package_id', 'thread_siblings_list')
                  if (Path(f'/sys/devices/system/cpu/cpu{cpu}/topology') / name).exists()} for cpu in allowed},
        affinity_policy='First half of allowed logical CPUs for Native/embedded/service; remaining logical CPUs for TCP clients, assigned round-robin. Four clients remain concurrent even if client CPUs are shared. Coordinator retains inherited affinity.',
        scope='One fresh CI job. No simultaneous build or other product phase in this job; no whole-host exclusivity, physical-core-disjointness, or old 4+4 topology claim.')
    require('VERSION_ID="24.04"' in host['os_release'] and host['glibc'] == ('glibc', '2.39'),
            'measurement runtime is not the intended Ubuntu 24.04 / glibc 2.39')
    return host


def preserve_original_records(product, public):
    source = Path(product['base'])
    destination = public / 'originals' / product['label']
    destination.mkdir(parents=True, exist_ok=False)
    for name in ('ci-execution.json', 'inventory.json'):
        shutil.copy2(source / name, destination / name)
    build_out = destination / 'build'
    build_out.mkdir()
    retained = {}
    for path in sorted((source / 'build').iterdir()):
        if path.is_file() and path.suffix in ('.json', '.jsonl', '.log', '.patch', '.stdout', '.stderr'):
            target = build_out / path.name
            shutil.copy2(path, target)
            require(sha(path) == sha(target), 'original build record copy differs')
            retained[path.name] = identity(target)
    return retained



def planned_order(family, cases, roles, blocks, seed):
    rng = random.Random(seed)
    mutable = copy.deepcopy(cases)
    order = []
    for block in range(blocks):
        if family == 'ordinary':
            rng.shuffle(mutable)
            ordered = mutable
        else:
            ordered = rng.sample(cases, len(cases))
        for case in ordered:
            for role in rng.sample(roles, len(roles)):
                order.append([block, role, *case] if family == 'ordinary' else [block, role, case['id']])
    return order


def paired_controls(panel, plan):
    """All three declared contrasts, after raw verification; this is not acceptance."""
    rows = [json.loads(line) for line in (panel / 'runs.jsonl').read_text().splitlines()]
    lua = plan['family'] == 'lua'
    def key(row):
        return row['case']['id'] if lua else '/'.join((row['surface'], row['mode'], row['workload']))
    def values(row):
        if lua:
            resources = row['resources']['measured']
            return dict(throughput=row['units_per_second'], cpu_ns=row['cpu_ns_per_unit'],
                        p99_us=row['p99_us'], rss_kib=resources['rss_kib'], pss_kib=resources['pss_kib'])
        return dict(throughput=row['commands_per_second'], cpu_ns=row['cpu_ns'],
                    p99_us=row['p99_us'], rss_kib=row['rss_kib'], pss_kib=row['pss_kib'])
    lookup = {(key(row), row['block'], row['role']): row for row in rows}
    reports = []
    for case in sorted({key(row) for row in rows}):
        for candidate, baseline in (('c0', 'p0'), ('c0', 'p1'), ('p1', 'p0')):
            blocks = []
            for block in range(plan['parameters']['blocks']):
                left = values(lookup[(case, block, baseline)])
                right = values(lookup[(case, block, candidate)])
                require(all(value > 0 for value in left.values()), 'non-positive warm comparison denominator')
                blocks.append(dict(block=block, baseline=left, candidate=right,
                                   ratios={metric: right[metric] / left[metric] for metric in left}))
            metrics = {}
            for metric in blocks[0]['ratios']:
                ratios = [row['ratios'][metric] for row in blocks]
                improved = [ratio > 1 if metric == 'throughput' else ratio < 1 for ratio in ratios]
                adverse = [ratio < 1 if metric == 'throughput' else ratio > 1 for ratio in ratios]
                metrics[metric] = dict(paired_ratios=ratios, median_ratio=median(ratios),
                                       median_change_pct=(median(ratios)-1)*100,
                                       improved_blocks=sum(improved), adverse_blocks=sum(adverse),
                                       unchanged_blocks=sum(ratio == 1 for ratio in ratios))
            reports.append(dict(case=case, baseline=baseline, candidate=candidate,
                                exact_ELF_AA=(candidate, baseline) == ('p1', 'p0'), blocks=blocks, metrics=metrics))
    return dict(complete=True, performance_accepted=False, comparisons=reports,
                throughput_scope='Lua workload units/second' if lua else 'Original ordinary commands/second denominator',
                CPU_scope=plan['cpu_scope'], P99_scope='Original pooled whole-batch histogram',
                caveat='Three blocks and a same-ELF control do not prove causation. Every adverse block is retained; this ordinary panel does not measure cold-start latency.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--job', required=True, choices=['ordinary-memory', 'ordinary-write', 'ordinary-sync'])
    parser.add_argument('--repo', required=True, type=Path)
    parser.add_argument('--artifacts', required=True, type=Path)
    parser.add_argument('--artifact-pins', required=True, type=Path)
    parser.add_argument('--private', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    repo, artifacts, private, public = (getattr(args, key).resolve() for key in
                                        ('repo', 'artifacts', 'private', 'output'))
    public.mkdir(parents=True, exist_ok=False)
    execution = dict(schema='pr158-global-main-e08-default-measure-execution-r1', job=args.job,
                     complete=False, failure=None, runner=None, started_unix=time.time(),
                     product_builds_executed=False, performance_accepted=False,
                     product_pair='Exact main6b95449 / bare e08ec3a; separate full-default normal source contracts',
                     ci=dict(run_id=os.environ.get('GITHUB_RUN_ID'), job=os.environ.get('GITHUB_JOB'),
                             attempt=os.environ.get('GITHUB_RUN_ATTEMPT'), workflow=os.environ.get('GITHUB_WORKFLOW')))
    private_owned = False
    deadline = time.monotonic() + 70 * 60

    def checkpoint():
        save(public / 'execution.json', execution)

    def interrupted(number, _frame):
        raise InterruptedError('main-e08 measurement wrapper received signal ' + str(number))

    signal.signal(signal.SIGINT, interrupted)
    signal.signal(signal.SIGTERM, interrupted)
    checkpoint()
    try:
        require(not private.exists() and not private.is_relative_to(public) and not public.is_relative_to(private),
                'output/private paths overlap or private work already exists')
        private.mkdir(parents=True, exist_ok=False)
        private_owned = True
        require(private.stat().st_dev == public.stat().st_dev, 'raw preservation requires the same filesystem')
        execution['helper_head'] = subprocess.check_output(['git', '-C', str(repo), 'rev-parse', 'HEAD'],
                                                          text=True, timeout=30).strip()
        source_pins = read(HERE / 'source-pins.json')
        require(all(sha(HERE / name) == row['sha256'] and (HERE / name).stat().st_size == row['bytes']
                    for name, row in source_pins.items()), 'frozen measurement input changed')
        active_workflow = repo / '.github/workflows/pr158-global-main-e08-measure-r1.yml'
        require(sha(active_workflow) == sha(HERE / active_workflow.name), 'active/helper workflow copies differ')
        execution['source_pins'] = identity(HERE / 'source-pins.json')
        execution['artifact_binding'] = identity(args.artifact_pins)
        products = products_with_pins(args.artifact_pins)
        execution['bound_products'] = products
        execution['host'] = capture_host()
        specifications = read(HERE / 'plan.json')
        selected = specifications['jobs'][args.job]
        roles = {role: specifications['roles'][role] for role in specifications['role_order']}
        require(list(roles) == ['p0', 'c0', 'p1'] and roles == {'p0': 'main', 'c0': 'e08', 'p1': 'main'},
                'role order or exact-parent AA relationship changed')
        require(selected['family'] == 'ordinary', 'only the actual common ordinary API is measured')
        params = selected['parameters']
        imported = {label: import_product(label, contract, artifacts, private)
                    for label, contract in products.items()}
        for product in imported.values():
            preserve_original_records(product, public)
        execution['imports'] = imported
        require(set(imported) == {'main', 'e08'}, 'exact main/e08 product roster differs')
        contracts = {label: product['feature_contract'] for label, product in imported.items()}
        require(all(value['source_role'] == label for label, value in contracts.items()),
                'normal source role differs from its independently verified closure')
        execution['normal_feature_closures'] = contracts
        execution['feature_closure_equality_required'] = False
        execution['equal_normal_feature_closure_observed'] = contracts['main'] == contracts['e08']
        source_directories = [read(Path(product['manifest']['path']))['base']['repository'] for product in imported.values()]
        require(len(set(source_directories)) == 1, 'normal pair used different source-directory spellings')
        execution['normal_source_directories'] = source_directories
        views = {role: localize_role(role, imported[label], private, public) for role, label in roles.items()}
        family = selected['family']
        selected_views = {role: view['manifests'][family] for role, view in views.items()}
        selected_binaries = {role: view['binaries'][family] for role, view in views.items()}
        for name, entry in selected_binaries['p0'].items():
            other = selected_binaries['p1'][name]
            left, right = Path(entry['path']).stat(), Path(other['path']).stat()
            require(entry['sha256'] == other['sha256'] and (left.st_dev, left.st_ino) == (right.st_dev, right.st_ino),
                    'parent A/A roles do not share the exact ELF inode')
        execution['role_views'] = views
        execution['same_ELF_AA_verified'] = True
        storage = private / 'storage'
        storage.mkdir()
        space = shutil.disk_usage(private)
        policy = specifications['storage_preflight']
        wal = params['max_wal_mib'] * 1024 * 1024 if selected['mode'] != 'memory' else 0
        required = policy['durable_live_and_failure_copy_wal_multiplicity'] * wal + policy['evidence_reserve_bytes']
        execution['disk_preflight'] = dict(free_after_imports=space.free, required_free=required,
            imported_bytes=sum(p['unpacked_bytes'] for p in imported.values()),
            download_archive_bytes=sum(p['contract']['archive_bytes'] for p in imported.values()),
            WAL_budget_bytes_per_live_cell=wal, live_and_failure_copy_allowance=2 * wal,
            evidence_reserve_bytes=policy['evidence_reserve_bytes'], aliases='hardlinks, no duplicate ELF bytes',
            scope=policy['scope'])
        checkpoint()
        require(space.free >= required, 'insufficient space for one storage plus failure preservation and raw evidence; no timing started')
        command = [sys.executable, str(HERE / family / 'run.py')]
        for role in roles:
            command += ['--role', role + '=' + selected_views[role]['path']]
        command += ['--output', str(private / 'panel'), '--storage', str(storage),
                    '--server-cpus', ','.join(map(str, execution['host']['service_cpus'])),
                    '--client-cpus', ','.join(map(str, execution['host']['client_cpus']))]
        command += ['--surfaces', *selected['surfaces'], '--modes', *selected['modes'],
                    '--workloads', *selected['workloads']]
        for key, value in params.items():
            command += ['--' + key.replace('_', '-'), str(value)]
        order = planned_order(family, selected['cases'], list(roles), params['blocks'], params['seed'])
        require(len(order) == selected['expected_cells'] and order == read(HERE / 'expected-orders.json')[args.job],
                'predeclared complete cell schedule differs')
        plan = dict(schema='pr158-global-main-e08-default-job-plan-r1', job=args.job, family=family,
                    command=command, order=order, expected_cells=selected['expected_cells'],
                    cases=selected['cases'], parameters=params, roles=roles, host=execution['host'],
                    measurement_sources=read(HERE / 'measurement-sources.json')[family],
                    localized_manifests={role: view['path'] for role, view in selected_views.items()},
                    localized_binaries=selected_binaries,
                    case_budgets=read(HERE / 'case-budgets.json')[args.job],
                    comparison='c0/p0 and c0/p1 in each case/block, plus p1/p0 exact-ELF AA; do not pool jobs',
                    cold_scope='Unchanged ordinary setup/warmup; no cold-start latency measurement',
                    cpu_scope='Native includes its driver process; TCP/TCP4 CPU and memory cover only the service process',
                    durability_scope='Ordinary Write/Sync, original four-client group variants; all replies/final state and normal-exit or service-SIGKILL reopen required. No power-loss claim',
                    affinity_scope='Actual coordinator allowed mask and observed server leader mask; unchanged driver preexec applies its declared mask. No new independent per-thread affinity sampling',
                    source_profile='Exact bare main and bare e08 O3/CGU1/ThinLTO/debug1; each complete default closure retained; no candidate stacked',
                    performance_accepted=False)
        if family == 'ordinary':
            plan.update(surfaces=selected['surfaces'], modes=selected['modes'], workloads=selected['workloads'])
        save(public / 'plan.json', plan)
        checkpoint()
        run_owned(command, repo, private, checkpoint, execution, deadline)
        require(all(sha(HERE / name) == row['sha256'] for name, row in source_pins.items()),
                'measurement source changed while panel ran')
        require(identity(args.artifact_pins) == execution['artifact_binding'], 'artifact binding changed during job')
        for view in views.values():
            for manifest in view['manifests'].values():
                require(identity(manifest['path']) == manifest, 'localized manifest changed')
            for binaries in view['binaries'].values():
                for entry in binaries.values():
                    require(sha(entry['path']) == entry['sha256'], 'measured ELF changed')
        execution['verification'] = verify_ordinary(private / 'panel', plan)
        save(public / 'paired-controls.json', paired_controls(private / 'panel', plan))
        execution['complete'] = True
    except BaseException as error:
        execution['failure'] = dict(type=type(error).__name__, message=str(error))
        raise
    finally:
        stage = execution.get('runner')
        quiet = stage is None or stage.get('quiescent') is True
        execution['archive_policy'] = 'quiescent_raw_and_receipts' if quiet else 'receipt_and_frozen_inputs_only_cleanup_unproven'
        execution['ended_unix'] = time.time()
        checkpoint()
        if quiet and private_owned:
            try:
                raw = public / 'raw'
                raw.mkdir(exist_ok=False)
                for name in ('runner.stdout.log', 'runner.stderr.log', 'panel', 'storage'):
                    source = private / name
                    if source.is_dir():
                        shutil.copytree(source, raw / name, copy_function=os.link)
                    elif source.is_file():
                        os.link(source, raw / name)
                inventory = {path.relative_to(public).as_posix(): identity(path)
                             for path in sorted(public.rglob('*')) if path.is_file()}
                save(public / 'inventory.json', dict(files=inventory, raw_quiescent=True,
                     evidence='All complete and failed cells from this one run. No stitched prefix, no cross-job pooling or adverse-result deletion. Original product artifacts remain separate.'))
            except BaseException as error:
                execution['complete'] = False
                execution['preservation_failure'] = dict(type=type(error).__name__, message=str(error))
                checkpoint()
                raise


if __name__ == '__main__':
    main()
