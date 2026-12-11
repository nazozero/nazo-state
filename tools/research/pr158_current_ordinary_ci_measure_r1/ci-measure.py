"""Two independent CI-host ordinary panels from exact existing normal O3 binaries."""
import argparse
import copy
import json
import os
from pathlib import Path
import platform
import random
import shutil
import signal
import subprocess
import sys
import time

from artifact_import import (identity, import_product, localize_role, products_with_current_pins,
                             read, require, save, sha)
from owned_runner import run_owned
from verify_panel import verify_panel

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


def planned_order(cases, roles, blocks, seed):
    # Exactly the original run.py algorithm: mutate the same case list across blocks.
    working = copy.deepcopy(cases)
    order, rng = [], random.Random(seed)
    for block in range(blocks):
        rng.shuffle(working)
        for case in working:
            order.extend([block, role, *case] for role in rng.sample(roles, len(roles)))
    return order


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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--job', required=True, choices=['common', 'embedded'])
    parser.add_argument('--repository', type=Path, default=Path.cwd())
    parser.add_argument('--artifacts', type=Path, default=Path('artifacts'))
    parser.add_argument('--current-pins', type=Path, required=True)
    parser.add_argument('--private', type=Path, default=Path('ci-private'))
    parser.add_argument('--output', type=Path, default=Path('ci-results'))
    args = parser.parse_args()
    repo, artifacts, private, public = (path.resolve() for path in
                                       (args.repository, args.artifacts, args.private, args.output))
    public.mkdir(parents=True, exist_ok=False)
    execution = dict(schema='pr158-current-ordinary-ci-measure-r1', job=args.job, complete=False,
        started_unix=time.time(), environment_kind='Fresh GitHub Ubuntu 24.04 measurement job',
        github={name: os.environ.get(name) for name in ('GITHUB_REPOSITORY', 'GITHUB_RUN_ID',
                  'GITHUB_RUN_ATTEMPT', 'GITHUB_JOB', 'GITHUB_SHA', 'RUNNER_NAME', 'RUNNER_OS', 'RUNNER_ARCH')},
        compiler_executed=False, performance_accepted=False, runtime_data_reconstructed=False,
        source_scope='Fixed current 7b434 against historical main or ff77. No result applies automatically to later d349 or current moving PR head.',
        cross_job_scope='Common and embedded jobs are separate hosts/experiments. Do not pool blocks or compare absolute results across jobs.',
        archive_policy='receipt_only_until_quiescent')

    def checkpoint():
        save(public / 'execution.json', execution)

    def interrupted(number, _frame):
        raise InterruptedError('CI wrapper interrupted by signal ' + str(number))

    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    checkpoint()
    deadline = time.monotonic() + 70 * 60
    private_owned = False
    try:
        require(not public.is_relative_to(private) and not private.is_relative_to(public),
                'private execution and public evidence directories must be separate')
        private.mkdir(parents=True, exist_ok=False)
        private_owned = True
        execution['private_directory_owned'] = True
        execution['actual_workflow_head'] = subprocess.check_output(
            ['git', '-C', str(repo), 'rev-parse', 'HEAD'], text=True, timeout=10).strip()
        require(execution['github']['GITHUB_SHA'] == execution['actual_workflow_head'],
                'workflow checkout does not match its event source')
        source_pins = read(HERE / 'source-pins.json')
        require(all(identity(HERE / name)['sha256'] == row['sha256']
                    and (HERE / name).stat().st_size == row['bytes'] for name, row in source_pins.items()),
                'published measurement source differs from its frozen pins')
        measurement_pins = read(HERE / 'measurement-sources.json')
        require(set(measurement_pins) == {'run.py', 'service_launch.py', 'summary.py', 'driver.rs'}
                and all(sha(HERE / name) == value for name, value in measurement_pins.items()),
                'unified runner/launcher/summary/original driver changed')
        specifications = read(HERE / 'plan.json')
        selected = specifications['jobs'][args.job]
        roles = dict(selected['roles'])
        require(list(roles) == ['p0', 'c0', 'p1'] and roles['p0'] == roles['p1']
                and roles['c0'] == 'current', 'role order or exact-ELF A/A product changed')
        require(args.current_pins.resolve() == HERE / 'current-artifact-pins.json'
                and 'current-artifact-pins.json' in source_pins,
                'runtime artifact pins must be the separately frozen published pin document')
        products = products_with_current_pins(args.current_pins.resolve())
        builder_sources = read(HERE / 'normal-builder-sources.json')
        execution['sources'] = dict(wrapper=identity(__file__), source_pins=identity(HERE / 'source-pins.json'),
            measurement_sources=measurement_pins, plan=identity(HERE / 'plan.json'),
            current_artifact_pins=identity(args.current_pins), original_builder_sources=builder_sources)
        execution['products'] = products
        execution['roles'] = roles
        execution['host'] = capture_host()
        execution['imports'] = {}
        checkpoint()
        for label in dict.fromkeys(roles.values()):
            product = import_product(label, products[label], artifacts, private, builder_sources)
            product['retained_build_records'] = preserve_original_records(product, public)
            execution['imports'][label] = product
            checkpoint()
        views = {role: localize_role(role, execution['imports'][label], private, public)
                 for role, label in roles.items()}
        execution['localized_views'] = views
        first = views['p0']['binaries']
        require({name: row['sha256'] for name, row in first.items()}
                == {name: row['sha256'] for name, row in views['p1']['binaries'].items()},
                'A/A roles are not exactly the same executable bytes')
        for name in first:
            a, b = Path(first[name]['path']).stat(), Path(views['p1']['binaries'][name]['path']).stat()
            require((a.st_dev, a.st_ino) == (b.st_dev, b.st_ino), 'A/A role is not a hardlink to the same ELF')
        for name in set.intersection(*(set(view['binaries']) for view in views.values())):
            require(len({len(view['binaries'][name]['path']) for view in views.values()}) == 1,
                    'corresponding role executable path lengths differ')
        # Do not normalize features, dependency unions or historical source paths.
        for key in ('profile', 'checked_in_release_profile', 'service_codegen_units', 'rustc', 'cargo',
                    'driver_source_sha256', 'wrapper_sha256'):
            require(len({json.dumps(read(view['localized']['path'])[key], sort_keys=True)
                         for view in views.values()}) == 1, 'compiler/driver contract differs: ' + key)
        ignored = {'CARGO_TARGET_DIR', 'CARGO_BUILD_JOBS', 'CARGO_INCREMENTAL', 'RUSTC', 'RUSTC_WRAPPER'}
        environments = [{key: value for key, value in read(view['localized']['path'])['environment'].items()
                         if key not in ignored and not key.startswith(('CARGO_PROFILE_DEV_', 'CARGO_PROFILE_TEST_'))}
                        for view in views.values()]
        require(len({json.dumps(value, sort_keys=True) for value in environments}) == 1,
                'effective release compiler overrides differ')
        params = specifications['parameters']
        command = [sys.executable, str(HERE / 'run.py')]
        for role, view in views.items():
            command += ['--role', role + '=' + view['localized']['path']]
        command += ['--output', str(private / 'panel'), '--storage', str(private / 'storage'),
                    '--surfaces', *selected['surfaces'], '--modes', *selected['modes'],
                    '--workloads', *specifications['workloads'],
                    '--server-cpus', ','.join(map(str, execution['host']['service_cpus'])),
                    '--client-cpus', ','.join(map(str, execution['host']['client_cpus']))]
        for key, value in params.items():
            command += ['--' + key.replace('_', '-'), str(value)]
        order = planned_order(selected['cases'], list(roles), params['blocks'], params['seed'])
        require(len(order) == selected['expected_cells']
                and order == read(HERE / 'expected-orders.json')[args.job],
                'declared cell count or frozen randomized order differs')
        plan = dict(schema='pr158-current-ordinary-ci-execution-plan-r1', job=args.job,
                    command=command, order=order, expected_cells=selected['expected_cells'],
                    cases=selected['cases'], surfaces=selected['surfaces'], modes=selected['modes'],
                    workloads=specifications['workloads'], parameters=params, roles=roles,
                    host=execution['host'], measurement_sources=measurement_pins,
                    localized_manifests={role: view['localized']['path'] for role, view in views.items()},
                    localized_binaries={role: view['binaries'] for role, view in views.items()},
                    connection_limit='max(measured clients + 1, len(service CPUs)); TCP4 stays four clients',
                    cpu_scope='Native, Commands and request include the driver process; TCP1/TCP4 count only the service process. TCP4 uses original coordinator wall throughput denominator.',
                    durability_scope='Memory, ordinary Write and ordinary Sync. TCP4 durable modes are original write-group/sync-group. Acknowledged final state plus normal-exit or service-SIGKILL reopen; no power-loss simulation.',
                    comparison='c0/p0 and c0/p1 within each case/block, plus p1/p0 exact-ELF A/A. All adverse results retained; no acceptance from three consistent directions alone.')
        save(public / 'plan.json', plan)
        checkpoint()
        run_owned(command, repo, private, checkpoint, execution, deadline)
        require(all(sha(HERE / name) == row['sha256'] for name, row in source_pins.items()),
                'measurement source changed while the panel ran')
        for view in views.values():
            require(sha(view['localized']['path']) == view['localized']['sha256'], 'role manifest changed')
            for entry in view['binaries'].values():
                require(sha(entry['path']) == entry['sha256'], 'measured executable changed')
        execution['verification'] = verify_panel(private / 'panel', plan)
        execution['complete'] = True
    except BaseException as error:
        execution['failure'] = dict(type=type(error).__name__, message=str(error))
        raise
    finally:
        stage = execution.get('runner')
        quiet = stage is None or stage.get('quiescent') is True
        execution['archive_policy'] = 'quiescent_raw_and_receipts' if quiet else 'receipt_only_cleanup_unproven'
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
                    evidence='All successful and failed cell records from this single run. No retry stitching, cross-job pooling or adverse-result deletion. Imported product ELFs remain in their original build artifacts.'))
            except BaseException as error:
                execution['complete'] = False
                execution['preservation_failure'] = dict(type=type(error).__name__, message=str(error))
                checkpoint()
                raise


if __name__ == '__main__':
    main()
