"""Validate audited normal servers and the actual std client, then run108 fixed cells."""
import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import signal
import subprocess
import sys
import time

from artifact_import import identity, import_product, products_with_pins, read, require, save, sha
from linked_client import import_linked_client
from owned_runner import run_owned
from verify import configuration, verify_panel

HERE = Path(__file__).resolve().parent
WORKFLOW = 'pr158-compiled-body-fixed-phase-tcp-r1.yml'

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




def stat_identity(path):
    item = Path(path).stat()
    return dict(device=item.st_dev, inode=item.st_ino, bytes=item.st_size,
                mtime_ns=item.st_mtime_ns, ctime_ns=item.st_ctime_ns)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', required=True, type=Path)
    parser.add_argument('--artifacts', required=True, type=Path)
    parser.add_argument('--artifact-pins', required=True, type=Path)
    parser.add_argument('--private', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    repo, artifacts, private, public = (getattr(args, key).resolve() for key in
                                        ('repo', 'artifacts', 'private', 'output'))
    public.mkdir(parents=True, exist_ok=False)
    execution = dict(schema='pr158-compiled-body-fixed-phase-tcp-execution-r1',
        complete=False, failure=None, runner=None, link=None, started_unix=time.time(),
        product_builds_executed=False, client_links_executed=0, performance_accepted=False,
        product_pair='common639b169 / compiled-bodyebe138; no embedded measurement',
        ci=dict(run_id=os.environ.get('GITHUB_RUN_ID'), job=os.environ.get('GITHUB_JOB'),
                attempt=os.environ.get('GITHUB_RUN_ATTEMPT'), workflow=os.environ.get('GITHUB_WORKFLOW')))
    private_owned = False
    deadline = time.monotonic() + 70 * 60

    def checkpoint():
        save(public / 'execution.json', execution)

    def interrupted(number, _frame):
        raise InterruptedError('fixed-phase wrapper interrupted by signal ' + str(number))

    signal.signal(signal.SIGINT, interrupted)
    signal.signal(signal.SIGTERM, interrupted)
    checkpoint()
    try:
        require(not private.exists() and not private.is_relative_to(public)
                and not public.is_relative_to(private), 'private/output paths overlap or private exists')
        private.mkdir(parents=True, exist_ok=False)
        private_owned = True
        require(private.stat().st_dev == public.stat().st_dev,
                'raw preservation requires the same filesystem')
        execution['helper_head'] = subprocess.check_output(
            ['git', '-C', str(repo), 'rev-parse', 'HEAD'], text=True, timeout=30).strip()
        pins = read(HERE / 'source-pins.json')
        require(all(sha(HERE / name) == row['sha256'] and (HERE / name).stat().st_size == row['bytes']
                    for name, row in pins.items()), 'frozen measurement input differs')
        require(sha(repo / '.github/workflows' / WORKFLOW) == sha(HERE / WORKFLOW),
                'active/helper workflow copies differ')
        execution['source_pins'] = identity(HERE / 'source-pins.json')
        execution['artifact_binding'] = identity(args.artifact_pins)
        products = products_with_pins(args.artifact_pins)
        require(set(products) == {'parent', 'body'}, 'product labels differ')
        execution['bound_products'] = products
        host = capture_host()
        # The reused topology recorder describes the original multi-client policy.
        # This new fixed TCP-only job selects exactly one client from that split.
        host['used_client_cpu'] = host['client_cpus'][0]
        host['affinity_policy'] = ('First half of allowed logical CPUs for service; '
            'one client on the first remaining logical CPU. Actual masks/TIDs retained per checkpoint. '
            'Coordinator keeps inherited mask; no physical-core-disjointness or host-exclusivity claim.')
        execution['host'] = host
        specification, _, order = configuration()
        execution['fixed_order_cells'] = len(order)
        execution['scope'] = dict(mode='memory', clients=1, ordinal=72, lifecycle=36,
            original1377_changed=False, embedded_enabled=False, allocation_observer=False,
            private_cache_counters=False, p99_reportable=False, throughput_acceptance=False)
        checkpoint()
        # Read and verify the successful std-link artifact; no compiler is started here.
        execution['link'] = import_linked_client(private)
        checkpoint()
        imported = {label: import_product(label, products[label], artifacts, private)
                    for label in ('parent', 'body')}
        for product in imported.values():
            preserve_original_records(product, public)
        execution['imports'] = imported
        require(imported['parent']['feature_contract'] == imported['body']['feature_contract'],
                'normal dependency features/profiles differ; no normalization')
        source_directories = [read(product['manifest']['path'])['base']['repository']
                              for product in imported.values()]
        require(len(set(source_directories)) == 1, 'normal pair source-directory spelling differs')
        execution['normal_source_directories'] = source_directories
        identities = {'driver': execution['link']['binary']}
        product_servers = {}
        for label, product in imported.items():
            entry = read(product['manifest']['path'])['binaries']['server']
            path = Path(product['base']) / 'build' / Path(entry['path']).name
            # Full archive and ELF body verification already completed in import_product.
            identities[label] = dict(path=str(path), bytes=path.stat().st_size, sha256=entry['sha256'])
            product_servers[label] = path
        roles = {}
        for role in specification['role_order']:
            label = specification['roles'][role]
            target = private / 'roles' / role
            target.mkdir(parents=True, exist_ok=False)
            os.link(product_servers[label], target / 'server')
            os.link(Path(identities['driver']['path']), target / 'driver')
            roles[role] = dict(product=label, server=str(target / 'server'), driver=str(target / 'driver'),
                server_sha256=identities[label]['sha256'], driver_sha256=identities['driver']['sha256'])
        # Capture stats only after creating all aliases, since link creation changes inode ctime.
        for role in roles.values():
            role['stat'] = dict(server=stat_identity(role['server']), driver=stat_identity(role['driver']))
        require(roles['p0']['stat']['server'] == roles['p1']['stat']['server'],
                'p0/p1 are not the exact same server inode')
        require(all(role['stat']['driver'] == roles['p0']['stat']['driver'] for role in roles.values()),
                'all roles must use the same exact common client inode')
        save(private / 'roles.json', roles)
        execution['roles'] = roles
        execution['executables_before'] = identities
        space = shutil.disk_usage(private)
        execution['disk_preflight'] = dict(free_after_imports=space.free,
            required_free=specification['storage_reserve_bytes'],
            imported_bytes=sum(product['unpacked_bytes'] for product in imported.values()),
            downloaded_archive_bytes=sum(contract['archive_bytes'] for contract in products.values()),
            measured_storage='One fresh Memory service at a time; no WAL or retained products in final raw artifact.')
        require(space.free >= specification['storage_reserve_bytes'], 'insufficient raw evidence reserve')
        command = [sys.executable, str(HERE / 'run.py'), '--roles', str(private / 'roles.json'),
            '--output', str(private / 'panel'), '--service-cpus', ','.join(map(str, host['service_cpus'])),
            '--client-cpu', str(host['used_client_cpu'])]
        checkpoint()
        run_owned(command, repo, private, checkpoint, execution, deadline)
        require(all(sha(HERE / name) == row['sha256'] and (HERE / name).stat().st_size == row['bytes']
                    for name, row in pins.items()), 'measurement source changed during panel')
        require(identity(args.artifact_pins) == execution['artifact_binding'], 'artifact binding changed')
        require(identity(HERE / 'source-pins.json') == execution['source_pins'], 'source-pin map changed')
        execution['executables_after'] = {label: identity(row['path']) for label, row in identities.items()}
        require(execution['executables_after'] == identities, 'normal server or common client bytes changed')
        for role in roles.values():
            require(dict(server=stat_identity(role['server']), driver=stat_identity(role['driver']))
                    == role['stat'], 'role inode identity changed')
        review = verify_panel(private / 'panel')
        save(public / 'paired-costs.json', review)
        execution['verification'] = dict(complete=review['complete'], cells=review['cells'],
            ordinal_cells=review['ordinal_cells'], lifecycle_cells=review['lifecycle_cells'],
            report=identity(public / 'paired-costs.json'), independent_review=False,
            performance_accepted=False)
        execution['complete'] = True
        print(json.dumps(dict(complete=True, cells=108, ordinal=72, lifecycle=36,
                              p99_reportable=False, performance_accepted=False)), flush=True)
    except BaseException as error:
        execution['failure'] = dict(type=type(error).__name__, message=str(error))
        raise
    finally:
        measurement = execution.get('runner')
        link = execution.get('link')
        # The linked-client importer does only synchronous HTTP/file reads, no child processes.
        quiet = measurement is None or measurement.get('quiescent') is True
        execution['archive_policy'] = ('quiescent_raw_and_receipts' if quiet
                                      else 'receipt_and_frozen_inputs_only_cleanup_unproven')
        execution['ended_unix'] = time.time()
        checkpoint()
        if quiet and private_owned:
            try:
                raw = public / 'raw'
                raw.mkdir(exist_ok=False)
                for name in ('linked-client', 'runner.stdout.log', 'runner.stderr.log', 'panel', 'roles.json'):
                    source = private / name
                    if source.is_dir():
                        shutil.copytree(source, raw / name, copy_function=os.link)
                    elif source.is_file():
                        os.link(source, raw / name)
                inventory = {path.relative_to(public).as_posix(): identity(path)
                             for path in sorted(public.rglob('*')) if path.is_file()}
                save(public / 'inventory.json', dict(files=inventory, raw_quiescent=True,
                    evidence='All complete/failed raw cells, stdout, ACKs, phase memory/CPU/task observations, and link outputs from this one job. No stitched prefix or removed adverse value. Normal product ELFs remain in their original audited artifacts.'))
            except BaseException as error:
                execution['complete'] = False
                execution['preservation_failure'] = dict(type=type(error).__name__, message=str(error))
                checkpoint()
                raise


if __name__ == '__main__':
    main()
