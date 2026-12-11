"""Serial Native correctness, four normal O3 builds, and a declared CI panel."""
import argparse
import copy
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import re
import shutil
import signal
import subprocess
import sys
import time

from analyze import analyze
from build import FEATURES, PROFILE
from owned import require, run_owned, save

HERE = Path(__file__).resolve().parent
EXPECTED_ALL = ['default', 'fixed-clock', 'json', 'key-watch', 'persistence', 'postcard-codec',
                'probabilistic', 'replication', 'search', 'sharded-bytes', 'timeseries', 'vector']
COMMON = ['byte_memory::table::memory_tests::publication_accounting_matches_physical_tables_after_guard_exits',
          'byte_memory::table::memory_tests::publication_accounting_covers_exclusive_restore_and_rejection',
          'byte_memory::table::memory_tests::publication_accounting_records_and_bounds_owner_layout',
          'byte_memory::table::memory_tests::owned_capacity_and_payload_follow_layouts_growth_expiry_and_reclaim',
          'byte_memory::table::memory_tests::access_words_survive_rehash_layout_moves_and_respect_lrm_and_no_touch',
          'byte_memory::table::memory_tests::deferred_purge_runs_after_transaction_guards_and_sampling_keeps_metadata']
LAYOUT = 'byte_memory::table::memory_tests::publication_accounting_records_and_bounds_owner_layout'
ACK = ['commit::tests::concurrent_acknowledgements_survive_process_kill',
       'journal::tests::acknowledged_frames_survive_process_kill',
       'durable::renewal_tests::acknowledged_renewal_and_field_survive_sigkill_after_initial_deadline']
IGNORED = {'commit::tests::crash_group_writer', 'journal::tests::crash_writer_subprocess'}


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def identity(path):
    path = Path(path).resolve()
    return dict(path=str(path), bytes=path.stat().st_size, sha256=sha(path))


def read(path):
    return json.loads(Path(path).read_text())


def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args], text=True, timeout=60).strip()


def check_source(repo, contract):
    require(git(repo, 'rev-parse', 'HEAD') == contract['head']
            and git(repo, 'rev-parse', 'HEAD^{tree}') == contract['tree']
            and not git(repo, 'status', '--porcelain'), 'source head/tree/cleanliness differs')
    for name, expected in contract['files'].items():
        require((repo / name).stat().st_size == expected['bytes'] and sha(repo / name) == expected['sha256'],
                'source content differs: ' + name)


def read_layout(log):
    blocks = re.findall(r'^---- ' + re.escape(LAYOUT) + r' stdout ----\n(.*?)'
                        r'(?=^---- \S+ stdout ----\n|^successes:\n|^failures:\n|^test result:|\Z)',
                        log, re.M | re.S)
    require(len(blocks) == 1, 'expected one successful layout-test stdout block')
    rows = re.findall(r'^ACCOUNTING_LAYOUT (.+)$', blocks[0], re.M)
    require(len(rows) == 1, 'expected one layout observation in its own test stdout')
    layout = json.loads(rows[0])
    expected = {'table_lock', 'previous_table_lock', 'table_lock_align', 'shard', 'previous_shard',
                'shard_align', 'store', 'store_align', 'one_shard_owned', 'many_shards_owned'}
    require(set(layout) == expected and all(type(value) is int and value > 0 for value in layout.values()),
            'layout observation fields or values differ')
    require(layout['table_lock'] <= layout['previous_table_lock']
            and layout['shard'] <= layout['previous_shard'], 'accounting owner/shard layout grew')
    return layout


def verify_gates(directory, sources):
    record = read(directory / 'execution.json')
    require(record['complete'] and len(record['stages']) == 4, 'four correctness gates incomplete')
    require('commit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a\n' in record['rustc'], 'gate compiler differs')
    require([(s['features_label'],s['role']) for s in record['stages']]
            == [(f,r) for f in ('default-fixed','all') for r in ('parent','candidate')], 'gate order differs')
    outputs = []
    for stage in record['stages']:
        role, label = stage['role'], stage['features_label']
        require(record['roles'][role]['head'] == sources[role]['head']
                and record['roles'][role]['tree'] == sources[role]['tree'], 'gate source differs')
        expected = FEATURES['default'] if label == 'default-fixed' else EXPECTED_ALL
        require(stage['state'] == 'finished' and stage['build_exit_code'] == stage['test_exit_code'] == 0
                and sorted(stage['actual_features']) == expected
                and stage['profile'] == dict(opt_level='0', debuginfo=0, debug_assertions=True,
                                             overflow_checks=True, test=True), 'gate profile/features/exit differs')
        cell = directory / (role + '-' + label)
        rows = [json.loads(line) for line in (cell / 'cargo.jsonl').read_text().splitlines() if line.startswith('{')]
        artifacts = [r for r in rows if r.get('reason') == 'compiler-artifact'
                     and r.get('executable') and r['target']['name'] == 'nazo_state']
        require(len(artifacts) == 1 and artifacts[0]['fresh'] is False
                and artifacts[0]['profile'] == stage['profile']
                and artifacts[0]['features'] == stage['actual_features'], 'test artifact is not the captured fresh product')
        binary = Path(stage['executable'])
        require(binary.stat().st_size == stage['binary_bytes'] and sha(binary) == stage['binary_sha256'], 'gate ELF differs')
        require(stage.get('test_command') == [str(binary.resolve()), '--test-threads=1', '--show-output'],
                'complete gate invocation or successful-stdout capture differs')
        names = {line.removesuffix(': test') for line in (cell / 'list.txt').read_text().splitlines() if line.endswith(': test')}
        log = (cell / 'tests.log').read_text()
        statuses = re.findall(r'^test (\S+) \.\.\. (ok|FAILED|ignored)(?:,.*)?$', log, re.M)
        require(len(statuses) == len(names) and {n for n,_ in statuses} == names, 'gate actual roster differs')
        actual = dict(statuses)
        expected_common = COMMON
        require(all(actual.get(name) == 'ok' for name in expected_common + ACK)
                and {name for name,value in actual.items() if value == 'ignored'} == IGNORED
                and all(value in ('ok','ignored') for value in actual.values()), 'common/ACK/ignored gate outcome differs')
        summary = re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;', log)
        require(len(summary) == 1 and tuple(map(int,summary[0]))
                == (sum(v == 'ok' for v in actual.values()),0,len(IGNORED),0,0), 'gate summary differs')
        layout = read_layout(log)
        outputs.append(dict(role=role, features=label, passed=sum(v == 'ok' for v in actual.values()),
                            ignored=len(IGNORED), failures=0, filtered=0,
                            binary=identity(binary), actual_features=stage['actual_features'],
                            common_expected=len(expected_common),
                            common_passed=sum(actual.get(name) == 'ok' for name in COMMON),
                            common_not_compiled=[],
                            common_scope='all six are required; both selected gates enable persistence for the restore oracle',
                            accounting_layout=layout,
                            ack_all_pass=True))
    for label in ('default-fixed','all'):
        require((directory / ('parent-' + label) / 'list.txt').read_bytes()
                == (directory / ('candidate-' + label) / 'list.txt').read_bytes(), 'pair rosters differ')
    save(directory / 'verified.json', dict(complete=True, gates=outputs,
         scope='Native lib correctness only; ignored child helpers are covered by their real parent ACK tests. No performance result.'))
    return outputs


def archive_gate_copies(gates, output):
    archives = []
    for row in gates:
        source = Path(row['binary']['path'])
        require(not source.is_symlink() and source.resolve().parent.parent == output.resolve()
                and source.name == 'native-lib-tests'
                and source.parent.name == row['role'] + '-' + row['features'],
                'refuse to archive an unowned test executable')
        packed = source.with_suffix('.gz')
        with source.open('rb') as reader, gzip.open(packed, 'xb', compresslevel=6) as writer:
            shutil.copyfileobj(reader, writer)
        digest = hashlib.sha256(); count = 0
        with gzip.open(packed, 'rb') as reader:
            for chunk in iter(lambda: reader.read(1024*1024), b''):
                digest.update(chunk); count += len(chunk)
        require(digest.hexdigest() == row['binary']['sha256'] and count == row['binary']['bytes'], 'ELF archive roundtrip differs')
        archives.append(dict(original=row['binary'], archive=identity(packed), roundtrip_verified=True))
        source.unlink()  # only the helper-owned completed stage copy, never Cargo target
    save(output / 'test-copy-archives.json', archives)


def alias_manifest(manifest_path, destination):
    manifest = read(manifest_path)
    require(manifest['complete'], 'incomplete normal build')
    original = manifest['binaries']['native-driver']
    require(identity(original['path']) == original, 'normal executable identity differs')
    destination.mkdir(parents=True, exist_ok=False)
    binary = destination / 'native-driver'
    os.link(original['path'], binary)
    view = copy.deepcopy(manifest)
    view['binaries'] = {'native-driver':identity(binary)}
    view['alias_of_manifest'] = identity(manifest_path)
    save(destination / 'manifest.json', view)
    return destination / 'manifest.json'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--private', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    source, private, public = (p.resolve() for p in (args.source,args.private,args.output))
    public.mkdir(parents=True, exist_ok=False)
    execution = dict(schema='pr158-current-accounting-native-ci-research-r2', complete=False, performance_accepted=False,
        stages=[], started_unix=time.time(), github={k:os.environ.get(k) for k in
            ('GITHUB_RUN_ID','GITHUB_RUN_ATTEMPT','GITHUB_SHA','RUNNER_OS','RUNNER_ARCH')},
        archive_policy='receipt-only-until-owned-stages-quiescent')

    def checkpoint():
        save(public / 'execution.json', execution)

    def interrupted(number, _frame):
        raise InterruptedError('Native CI interrupted by signal ' + str(number))

    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    checkpoint()
    deadline = time.monotonic() + 70 * 60
    private_owned = False
    try:
        require(not private.is_relative_to(public) and not public.is_relative_to(private)
                and not source.is_relative_to(private) and not private.is_relative_to(source)
                and not source.is_relative_to(public) and not public.is_relative_to(source), 'source/private/public overlap')
        private.mkdir(parents=True, exist_ok=False); private_owned = True
        (private / 'stages').mkdir(); (private / 'builds').mkdir(); (private / 'panels').mkdir(); (private / 'aliases').mkdir()
        # Pin this bundle before invoking any build, test or workload.
        pins = read(HERE / 'source-pins.json')
        require(all(sha(HERE / name) == value for name,value in pins.items()), 'CI helper source differs')
        plan = read(HERE / 'plan.json'); sources = read(HERE / 'source-contract.json')['roles']
        execution.update(plan=plan, helper_hashes=pins, source_contract=sources)
        require(platform.system() == 'Linux' and platform.machine() == 'x86_64', 'expected Linux x86_64')
        rustc = subprocess.check_output(['rustc','-Vv'],text=True,timeout=10)
        require('commit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a\n' in rustc, 'wrong Rust compiler')
        execution['rustc'] = rustc
        execution['cargo'] = subprocess.check_output(['cargo','-V'],text=True,timeout=10).strip()
        allowed = sorted(os.sched_getaffinity(0)); require(len(allowed) >= 4, 'need at least four allowed logical CPUs')
        service, client = allowed[:len(allowed)//2], [allowed[-1]]
        execution['host'] = dict(uname=platform.uname()._asdict(), allowed_affinity=allowed,
            native_cpus=service, unused_client_cpus=client,
            topology={str(c):{n:(Path(f'/sys/devices/system/cpu/cpu{c}/topology')/n).read_text().strip()
                for n in ('core_id','physical_package_id','thread_siblings_list')
                if (Path(f'/sys/devices/system/cpu/cpu{c}/topology')/n).exists()} for c in allowed},
            isolation='One serial job; all its builds finish before all panels. No whole-host exclusivity claim.')
        # A clean inherited environment makes normal/gate flag contracts reviewable.
        for key in tuple(os.environ):
            if key.startswith('CARGO_PROFILE_') or key in ('RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','RUSTC',
                    'RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER','RUSTC_BOOTSTRAP','CARGO_BUILD_TARGET'):
                os.environ.pop(key)
        os.environ.update(CARGO_BUILD_JOBS='1', CARGO_INCREMENTAL='0', CARGO_TERM_COLOR='never', RUSTUP_TOOLCHAIN='1.100.0')
        checkpoint()

        def stage(label, command, cwd=source):
            directory = private / 'stages' / label; directory.mkdir()
            entry = dict(label=label, directory=str(directory)); execution['stages'].append(entry); checkpoint()
            run_owned(command, cwd, directory, checkpoint, entry, deadline)
            return directory

        # Both exact commits are obtained by actions/checkout (candidate depth 2).
        require(git(source,'rev-parse',sources['candidate']['head']+'^') == sources['parent']['head'], 'published pair is not direct parent/child')
        require(git(source,'rev-parse','HEAD') == sources['candidate']['head'], 'source checkout is not pinned candidate')
        check_source(source,sources['candidate'])
        stage('fetch', ['cargo','fetch','--locked'])
        for name in ('native-test-target','native-o3-target'):
            cache = private.parent / name
            require(not cache.exists(), 'private build target already exists: ' + str(cache))
            cache.mkdir()
            save(cache/'owner.json',dict(schema='pr158-ci-private-native-cache-r1',
                github_run_id=execution['github']['GITHUB_RUN_ID'],purpose=name))
        gate_sources = {}
        for role in ('parent','candidate'):
            tree = private.parent / ('native-gate-' + role)
            require(not tree.exists(), 'gate worktree already exists')
            git(source,'worktree','add','--detach','--no-checkout',str(tree),sources[role]['head'])
            git(tree,'sparse-checkout','set','--no-cone','/*','!/research/')
            git(tree,'checkout','--detach',sources[role]['head'])
            check_source(tree,sources[role]); gate_sources[role]=tree
        stage('four-gates', [sys.executable,str(HERE/'native-pair-gates.py'),
            '--parent',str(gate_sources['parent']),'--candidate',str(gate_sources['candidate']),
            '--output',str(private/'gates'),'--target',str(private.parent/'native-test-target')])
        gates = verify_gates(private/'gates',sources); execution['verified_gates']=gates; checkpoint()
        archive_gate_copies(gates,private/'gates')
        normal = {}
        for job in plan['normal_builds']:
            role, features = job['role'],job['features']; label=features+'-'+role
            git(source,'checkout','--detach',sources[role]['head']); check_source(source,sources[role])
            output=private/'builds'/label
            stage('build-'+label,[sys.executable,str(HERE/'build.py'),'--repo',str(source),
                '--output',str(output),'--target',str(private.parent/'native-o3-target'),'--features',features])
            manifest=read(output/'manifest.json')
            require(manifest['complete'] and manifest['source']['head']==sources[role]['head']
                    and manifest['source']['head_tree']==sources[role]['tree'], 'normal build source differs')
            normal[(features,role,'ordinary')]=output/'manifest.json'
            if features=='full':normal[(features,role,'controls')]=output/'controls-manifest.json'
        execution['normal_manifests']={':'.join(k):identity(v) for k,v in normal.items()}; checkpoint()
        # No compiler/archive/hash of large files overlaps a workload interval.
        for spec in plan['ordinary'] + plan['controls']:
            kind='controls' if 'context' in spec else 'ordinary'
            family=private/'aliases'/spec['id']; family.mkdir()
            roles={label:alias_manifest(normal[(spec['features'],role,kind)],family/label)
                   for label,role in [('p0','parent'),('c0','candidate'),('p1','parent')]}
            require(read(roles['p0'])['binaries']['native-driver']['sha256']
                    ==read(roles['p1'])['binaries']['native-driver']['sha256'],'A/A differs')
            cases=[('native',spec['mode'],work) for work in spec['workloads']]
            rng=random.Random(plan['timing']['seed']); order=[]
            for block in range(plan['timing']['blocks']):
                rng.shuffle(cases)
                for case in cases:
                    order.extend([block,role,*case] for role in rng.sample(list(roles),len(roles)))
            panel=private/'panels'/spec['id']
            command=[sys.executable,str(HERE/kind/'run.py')]
            for role,manifest in roles.items():command+=['--role',role+'='+str(manifest)]
            command+=['--output',str(panel),'--storage',str(private/'storage'),'--surfaces','native',
                '--modes',spec['mode'],'--workloads',*spec['workloads'],'--server-cpus',','.join(map(str,service)),
                '--client-cpus',','.join(map(str,client)),'--keys',str(spec['keys']),
                '--resident-keys',str(spec['resident_keys']),'--value-bytes',str(spec['value_bytes']),
                '--key-bytes',str(spec['key_bytes']),'--pipeline',str(spec['pipeline'])]
            for key in ('blocks','ms','max_ms','min_batches','timeout','seed'):
                command+=['--'+key.replace('_','-'),str(plan['timing'][key])]
            frozen=dict(spec=spec,command=command,order=order,
                role_manifests={k:identity(v) for k,v in roles.items()},
                context=spec.get('context'),comparisons=['c0/p0','c0/p1','p1/p0'])
            save(private/'panels'/(spec['id']+'-plan.json'),frozen)
            if 'context' in spec:os.environ['CAPABILITY_CONTEXT']=spec['context']
            else:os.environ.pop('CAPABILITY_CONTEXT',None)
            stage('panel-'+spec['id'],command)
            require(all(identity(path) == frozen['role_manifests'][role] for role,path in roles.items()),
                    'role view changed during panel')
            result=analyze(panel,spec,order,FEATURES[spec['features']],
                           {role:read(path) for role,path in roles.items()},plan['timing'])
            execution.setdefault('verified_panels',[]).append(dict(id=spec['id'],**result));checkpoint()
        require(sum(p['rows'] for p in execution['verified_panels'])==plan['expected_cells']['total'],'total cell count differs')
        require(all(sha(HERE/name)==value for name,value in pins.items()),'helper changed during job')
        execution['complete']=True
    except BaseException as error:
        execution['failure']=dict(type=type(error).__name__,message=str(error))
        raise
    finally:
        quiet=all(entry.get('runner',{}).get('quiescent') is True for entry in execution['stages'])
        execution['ended_unix']=time.time()
        execution['archive_policy']='quiescent-owned-evidence' if quiet else 'receipt-only-cleanup-unproven'
        checkpoint()
        if private_owned and quiet:
            try:
                raw=public/'raw';raw.mkdir(exist_ok=False)
                for name in ('stages','gates','builds','panels'):
                    path=private/name
                    if path.exists():shutil.copytree(path,raw/name,copy_function=os.link)
                # Alias manifests retain exact views; their ELF bytes already occur in builds.
                aliases = private/'aliases'
                if aliases.exists():
                    for path in sorted(aliases.rglob('manifest.json')):
                        destination=raw/path.relative_to(private)
                        destination.parent.mkdir(parents=True,exist_ok=True)
                        os.link(path,destination)
                # Failed or interrupted temporary state, if still present, is evidence.
                if (private/'storage').exists():shutil.copytree(private/'storage',raw/'storage',copy_function=os.link)
                inventory=[dict(path=str(p.relative_to(raw)),bytes=p.stat().st_size,sha256=sha(p))
                           for p in sorted(raw.rglob('*')) if p.is_file()]
                save(public/'inventory.json',inventory)
            except BaseException as error:
                execution['complete']=False
                execution['preservation_failure']=dict(type=type(error).__name__,message=str(error))
                checkpoint()
                raise


if __name__=='__main__':
    main()
