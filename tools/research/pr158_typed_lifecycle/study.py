#!/usr/bin/env python3
"""Frozen ordinary screen; build once, then measure only retained ELF bytes.

The original global controller owns workload, pairing and AA/AB calculations.
This adapter owns current source identities and independent fresh build roots.
The D demand driver is linked once for later review; no demand panel runs here.
"""
import argparse
import contextlib
import fcntl
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE))
import contracts
import framework
import measurement
import owned
import owner_signals
import stock_inputs

P = 'c7218b734c300c207c6f69959338aad2eb4e9fb3'
N = '53d5476e0b152e5581ef0699f5bdbab9110ea0a7'
SOURCES = {
    'baseline': dict(sha=P, tree='080fec200f737e4b37a514b3742de488670668e4'),
    'candidate': dict(sha=N, tree='079a200217ee08091da616d044044ceed0988419'),
}
SURFACES = ('native', 'tcp', 'tcp4', 'commands', 'request')
WORKLOADS = ('get', 'set', 'mixed20')
KINDS = ('server', 'native-driver', 'commands-driver', 'demand-driver', 'wire-driver',
         'cache-embedded-oracle', 'cache-tcp-oracle')
EXTERNS = ('nazo_state', 'nazo_state_server', 'serde_json', 'sha1', 'libc')
LOCAL_LOCK = Path('/workspace/scratch/nazo-state-pr158-heavy.lock')
DRIVER_OS_ENV = frozenset(('PATH', 'LANG', 'LC_ALL', 'TZ', 'TMPDIR'))


def require(value, reason):
    if not value:
        raise ValueError('HOLD: ' + reason)


def read(path):
    return json.loads(Path(path).read_text())


def save(path, value):
    framework.write_json(path, value)


def input_identities():
    files = sorted(p for p in HERE.rglob('*') if p.is_file())
    require(not any(p.is_symlink() or '__pycache__' in p.parts for p in files), 'unexpected helper input')
    return {p.relative_to(HERE).as_posix(): dict(bytes=p.stat().st_size, sha256=framework.digest(p)) for p in files}


def cells():
    inherited = contracts.panel('paired-native-tcp', 'memory')
    result = []
    for surface in SURFACES:
        for workload in WORKLOADS:
            original = 'native' if surface in ('commands', 'request') else surface
            row = dict(next(c for c in inherited if c['surface'] == original and c['workload'] == workload))
            row.update(surface=surface, id=f'{len(result)+1:02}-{surface}-memory-{workload}-v{row["value_bytes"]}-p{row["pipeline"]}')
            result.append(row)
    return result


def frozen():
    config = read(HERE/'frozen-study.json')
    require(config['sources'] == SOURCES, 'only the frozen c721 / 53d pair is permitted')
    require(config['ordinary_cases'] == [[s, 'memory', w] for s in SURFACES for w in WORKLOADS], 'fixed 15-case inventory changed')
    require(config['pairs_per_phase'] == 4 and config['maximum_windows'] == 240, 'original four AA and four AB pairs required')
    require(config['build_budget_seconds'] == 18000 and config['measurement_budget_seconds'] == 3600,
            'frozen build and measurement budgets changed')
    require(config['minimum_build_free_bytes'] == 2147483648 and config['build_jobs'] == 2,
            'frozen build resource bounds changed')
    require(config['performance_accepted'] is False and config['demand_execution_enabled'] is False, 'scope changed')
    for name, pin in read(HERE/'provenance.json')['files'].items():
        path = HERE/name
        require(path.stat().st_size == pin['bytes'] and framework.digest(path) == pin['sha256'], 'reused input changed: '+name)
    return config


@contextlib.contextmanager
def heavy_lock(path, expected_inode):
    path = path.resolve()
    if LOCAL_LOCK.exists():
        require(path.exists() and os.path.samefile(path, LOCAL_LOCK), 'this host must use the existing shared heavy lock')
        require(expected_inode == 265119, 'this host requires the known shared lock inode')
    with path.open('a+') as stream:
        stat = os.fstat(stream.fileno())
        require(expected_inode is None or stat.st_ino == expected_inode, 'heavy lock identity changed')
        fcntl.flock(stream, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield dict(path=str(path), device=stat.st_dev, inode=stat.st_ino, exclusive=True)


def validate_held_lock(identity):
    path = Path(identity['path']).resolve()
    stat = path.stat()
    require(identity['exclusive'] is True and (stat.st_dev, stat.st_ino) ==
            (identity['device'], identity['inode']), 'outer resource lock incarnation changed')
    if LOCAL_LOCK.exists():
        require(os.path.samefile(path, LOCAL_LOCK) and stat.st_ino == 265119,
                'measurement bypassed this host shared resource lock')
    with path.open('r+') as probe:
        try:
            fcntl.flock(probe, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return
    raise ValueError('HOLD: outer resource lock is not held during measurement')


class Build(framework.Study):
    def command(self, *args, **kwargs):
        return owner_signals.command(self, self.args.owner_signals, framework, *args, **kwargs)

    def build(self, role):
        try:
            return super().build(role)
        finally:
            original_error = sys.exc_info()[1]
            try:
                ledger = stock_inputs.retain_link_inputs(self, role)
                if original_error is None:
                    require(ledger['complete'], role+': incomplete retained link inputs')
                path = self.output/'builds'/role/'manifest.json'
                if path.is_file():
                    manifest = self.manifests.get(role, read(path))
                    manifest['retained_link_inputs'] = dict(path='builds/'+role+'/link-inputs.json',
                        sha256=framework.digest(path.parent/'link-inputs.json'), complete=ledger['complete'])
                    save(path, manifest)
            except BaseException as retention_error:
                self.state['link_input_retention_failure'] = repr(retention_error)
                if original_error is None:
                    raise

    def preflight(self):
        initial_inputs = input_identities()
        config = frozen()
        require(config['source_build_enabled'] is True, 'frozen candidate source correctness is still HOLD')
        require(sys.platform == 'linux' and os.uname().machine == 'x86_64',
                'this frozen build uses Linux x86_64 ELF/process controls')
        require(not self.git('infra-clean', 'status', '--porcelain'), 'commit the helper before execution')
        self.topology = framework.topology()
        sources = {role: contracts.source_contract(ROOT, pin['sha'], final=True, commands=True) for role, pin in SOURCES.items()}
        require(all(sources[r]['tree'] == SOURCES[r]['tree'] for r in sources), 'source tree differs')
        self.git('pair-ancestry', 'merge-base', '--is-ancestor', P, N)
        self.rustc = self.command('rustc-version', ['rustc', '-Vv']).read_text()
        self.cargo = self.command('cargo-version', ['cargo', '-V']).read_text()
        require(self.rustc.startswith('rustc 1.100.0 '), 'Rust 1.100.0 required')
        self.compiler = str(Path(self.command('rustc-path', ['rustup', 'which', '--toolchain', '1.100.0', 'rustc']).read_text().strip()).resolve())
        with Path(self.compiler).open('rb') as stream:
            require(stream.read(4) == b'\x7fELF', 'real rustc ELF required')
        require(self.command('compiler-version', [self.compiler, '-Vv']).read_text() == self.rustc, 'compiler/shim differ')
        self.compiler_identity = dict(path=self.compiler, bytes=Path(self.compiler).stat().st_size, sha256=framework.digest(self.compiler))
        self.env['RUSTC'] = self.compiler
        self.environment['RUSTC'] = self.compiler
        require(input_identities() == initial_inputs, 'helper changed during preflight')
        self.plan = dict(schema='pr158-typed-lifecycle-build-v2', sources=sources, config=config,
            topology=self.topology, environment=self.environment, profile=contracts.PROFILE, harness=initial_inputs,
            compiler_elf=self.compiler_identity, lock=self.args.lock_identity, runner_resources=framework.memory_limits(),
            architecture=os.uname().machine,
            infra_head=self.git('infra-head', 'rev-parse', 'HEAD'), infra_tree=self.git('infra-tree', 'rev-parse', 'HEAD^{tree}'),
            performance_accepted=False)
        save(self.output/'plan.json', self.plan)
        self.plan_sha256 = framework.digest(self.output/'plan.json')
        require(shutil.disk_usage(self.work).free >= config['minimum_build_free_bytes'], 'insufficient free disk; no profile fallback')
        self.host_snapshot('before-build')

    def independent_arm(self, role):
        self.measured = self.work/'sources'/role
        self.target = self.work/'targets'/role
        require(not self.measured.exists() and not self.target.exists(), 'source and target must both be new for each arm')
        self.measured.parent.mkdir(parents=True, exist_ok=True)
        self.target.parent.mkdir(parents=True, exist_ok=True)
        self.git('worktree-'+role, 'worktree', 'add', '--detach', str(self.measured), SOURCES[role]['sha'])
        # The base controller retains this dictionary in each manifest. Copy it
        # before selecting the next arm so the parent keeps its actual target.
        self.env = dict(self.env, CARGO_TARGET_DIR=str(self.target))
        self.environment = dict(self.environment, CARGO_TARGET_DIR=str(self.target))
        self.build(role)
        manifest = self.manifests[role]
        anchors = []
        for record in manifest['actual_rustc_commands']:
            inputs = [Path(token) for token in record['argv'] if token.endswith('.rs')]
            require(len(inputs) == 1, role+': one actual rustc source required')
            source = (self.measured/inputs[0]).resolve()
            target = Path(framework.single_option(record['argv'], '--out-dir')).resolve()
            require(source.is_relative_to(self.measured) and target.is_relative_to(self.target), role+': input/out-dir crossed arm roots')
            relative = source.relative_to(self.measured).as_posix()
            blob = self.git('source-anchor-'+role+'-'+record['kind'], 'rev-parse', 'HEAD:'+relative, cwd=self.measured)
            require(self.git('source-bytes-'+role+'-'+record['kind'], 'hash-object', str(source)) == blob, role+': actual source differs from Git')
            anchors.append(dict(crate=record['crate'], kind=record['kind'], source=str(source), git_blob=blob,
                                sha256=framework.digest(source), out_dir=str(target)))
        first_party = [a for a in manifest['artifacts'] if Path(a['manifest_path']).resolve().is_relative_to(self.measured)]
        require(first_party and all(a['fresh'] is False for a in first_party), role+': reused first-party artifact')
        for artifact in first_party:
            require(all(Path(p).resolve().is_relative_to(self.target) for p in artifact['filenames']), role+': first-party output escaped target')
        manifest['build_anchors'] = dict(source_root=str(self.measured), target_root=str(self.target),
            first_party_rustc=anchors, first_party_artifacts=[{k:a[k] for k in ('package_id','manifest_path','target','profile','features','fresh','filenames')} for a in first_party])
        manifest['extra_inputs_complete'] = False
        save(self.output/'builds'/role/'manifest.json', manifest)
        self.link_demand_driver(role)
        self.cache_oracles(role)
        manifest['extra_inputs_complete'] = True
        save(self.output/'builds'/role/'manifest.json', manifest)

    def runtime_inputs(self, role, names):
        manifest = self.manifests[role]
        selected = {}
        for name in names:
            path = stock_inputs.select_runtime_rlib(manifest, name, self.target)
            selected[name] = str(path)
            if name not in manifest['linked_rlibs']:
                retained = self.output/'builds'/role/'rlibs'/path.name
                require(retained.is_file() and framework.digest(retained) == framework.digest(path),
                        role+': actual runtime extern was not retained: '+name)
                manifest['linked_rlibs'][name] = dict(path=str(retained), retained_path=str(retained.relative_to(self.output)),
                    source_path=str(path), bytes=retained.stat().st_size, sha256=framework.digest(retained), full_payload_retained=True)
        return selected

    def link_demand_driver(self, role):
        manifest = self.manifests[role]
        selected = self.runtime_inputs(role, EXTERNS)
        directories = sorted({str(Path(p).parent) for a in manifest['artifacts'] for p in a['filenames']})
        binary = self.work/'drivers'/role/'demand-driver'
        source = HERE/'demand-driver/lua_path_bench.rs'
        argv = [self.compiler, *contracts.DRIVER_FLAGS, '--crate-name', 'lua_path_bench']
        argv += [x for directory in directories for x in ('-L', 'dependency='+directory)]
        argv += [x for name, path in selected.items() for x in ('--extern', name+'='+path)]
        argv += [str(source), '-o', str(binary)]
        self.command(role+'-demand-driver', argv)
        record = self.retain_binary(binary, self.output/'builds'/role/'bin'/'demand-driver', role+'-demand-driver', elf=True)
        record.update(actual_command=argv, linked_rlibs={name:manifest['linked_rlibs'][name]['sha256'] for name in EXTERNS},
                      measured=False, source_commit='7e98d1d499cf23cafb4a4dce5ac444403b744f27')
        manifest['binaries']['demand-driver'] = record
        save(self.output/'builds'/role/'manifest.json', manifest)

    def cache_oracles(self, role):
        manifest = self.manifests[role]
        provenance = read(HERE/'cache-oracles/provenance.json')
        for name, pin in provenance['rust_inputs'].items():
            path = HERE/'cache-oracles'/name
            require(path.stat().st_size == pin['bytes'] and framework.digest(path) == pin['sha256'], 'cache oracle source changed: '+name)
        directories = sorted({str(Path(p).parent) for a in manifest['artifacts'] for p in a['filenames']})
        manifest['cache_oracles'] = dict(complete=False, provenance_sha256=framework.digest(HERE/'cache-oracles/provenance.json'), cases={})
        for kind in ('embedded', 'tcp'):
            label = 'cache-'+kind+'-oracle'
            names = provenance['direct_externs'][kind]
            selected = self.runtime_inputs(role, names)
            binary = self.work/'drivers'/role/label
            argv = [self.compiler, '--test', *contracts.DRIVER_FLAGS, '--crate-name', 'pr158_cache_'+kind+'_oracle']
            argv += [x for directory in directories for x in ('-L', 'dependency='+directory)]
            argv += [x for name, path in selected.items() for x in ('--extern', name+'='+path)]
            argv += [str(HERE/'cache-oracles'/(kind+'.rs')), '-o', str(binary)]
            self.command(role+'-'+label+'-link', argv)
            record = self.retain_binary(binary, self.output/'builds'/role/'bin'/label, role+'-'+label, elf=True)
            record.update(actual_command=argv, linked_rlibs={name:manifest['linked_rlibs'][name]['sha256'] for name in names}, measured=False)
            manifest['binaries'][label] = record
            save(self.output/'builds'/role/'manifest.json', manifest)
            data = self.output/'oracle-data'/role/kind
            data.mkdir(parents=True, exist_ok=False)
            environment = dict(self.env, TMPDIR=str(data), NAZO_TEST_DATA_ROOT=str(data),
                               NAZO_SERVER_UNDER_TEST=manifest['binaries']['server']['path'])
            listing = self.command(role+'-'+label+'-list', [record['path'], '--list', '--format', 'terse'],
                                   env=environment, timeout=provenance['execution_bounds_seconds']['list'])
            exact = provenance['exact_tests'][kind]
            require(listing.read_text().splitlines().count(exact+': test') == 1, role+': cache oracle exact name is missing or ambiguous')
            output = self.command(role+'-'+label+'-exact', [record['path'], exact, '--exact', '--test-threads=1', '--nocapture', '--color', 'never'],
                                  env=environment, timeout=provenance['execution_bounds_seconds']['each_exact'])
            require('test result: ok. 1 passed; 0 failed; 0 ignored;' in output.read_text(), role+': cache exact did not execute one passing test')
            manifest['cache_oracles']['cases'][kind] = dict(exact=exact, passed=True, elf_sha256=record['sha256'],
                server_sha256=manifest['binaries']['server']['sha256'], listing_path=str(listing.relative_to(self.output)),
                listing_sha256=framework.digest(listing), output_path=str(output.relative_to(self.output)), output_sha256=framework.digest(output))
            save(self.output/'builds'/role/'manifest.json', manifest)
        manifest['cache_oracles']['complete'] = True
        save(self.output/'builds'/role/'manifest.json', manifest)

    def release_target(self, role):
        target = self.work/'targets'/role
        require(self.target == target and not target.is_symlink(), 'refuse non-owned target cleanup')
        for item in [*self.manifests[role]['binaries'].values(), *self.manifests[role]['linked_rlibs'].values()]:
            require(framework.digest(item['path']) == item['sha256'], 'retained artifact changed before target release')
        ledger_path = self.output/'builds'/role/'link-inputs.json'
        require(framework.digest(ledger_path) == self.manifests[role]['retained_link_inputs']['sha256'], 'link input ledger changed')
        require(read(ledger_path)['complete'], 'incomplete retained link inputs before target release')
        shutil.rmtree(target)
        save(self.output/('target-release-'+role+'.json'), dict(path=str(target), released=True, completed_utc=framework.utc()))

    def run(self):
        self.preflight()
        self.independent_arm('baseline')
        self.shared_wire()
        self.release_target('baseline')
        self.independent_arm('candidate')
        self.manifests['candidate']['binaries']['wire-driver'] = self.manifests['baseline']['binaries']['wire-driver']
        save(self.output/'builds'/'candidate'/'manifest.json', self.manifests['candidate'])
        self.validate_builds()
        self.release_target('candidate')
        payload = self.output
        binaries = {}
        for role, manifest in self.manifests.items():
            require(manifest['extra_inputs_complete'] is True, role+': extra inputs are incomplete')
            binaries[role] = {}
            for kind in KINDS:
                item = manifest['binaries'][kind]
                relative = Path(item['retained_path'])
                path = payload/relative
                require(framework.digest(path) == item['sha256'], 'payload ELF changed')
                binaries[role][kind] = dict(path=relative.as_posix(), bytes=item['bytes'], sha256=item['sha256'])
        require(input_identities() == self.plan['harness'], 'helper changed while building or linking drivers')
        receipt = dict(schema='pr158-typed-lifecycle-frozen-elf-v2', sources=self.plan['sources'], profile=contracts.PROFILE,
            rustc=self.rustc, cargo=self.cargo, compiler_elf=self.compiler_identity, controller_inputs=self.plan['harness'],
            producer=dict(head=self.plan['infra_head'], tree=self.plan['infra_tree'], plan_sha256=self.plan_sha256),
            architecture=self.plan['architecture'],
            build_topology=self.topology, build_anchors={r:m['build_anchors'] for r,m in self.manifests.items()},
            binaries=binaries, build_manifests={r:framework.digest(self.output/'builds'/r/'manifest.json') for r in SOURCES},
            link_inputs={r:m['retained_link_inputs'] for r,m in self.manifests.items()},
            cache_oracles={r:m['cache_oracles'] for r,m in self.manifests.items()},
            frozen_at=framework.utc(), performance_accepted=False, demand_measured=False)
        save(payload/'receipt.json', receipt)
        save(self.output/'review-template.json', dict(schema='pr158-typed-lifecycle-measure-review-v1', decision='HOLD',
            payload_receipt_sha256=framework.digest(payload/'receipt.json'), reviewed_by='', reviewed_at='',
            actual_default_profile_and_fresh_inputs_reviewed=False,
            source_correctness={r:dict(**pin, passed=False, evidence='') for r,pin in SOURCES.items()},
            artifact=dict(run_id='', name='', receipt_sha256=framework.digest(payload/'receipt.json'))))
        self.state.update(status='HOLD_PENDING_INPUT_REVIEW', stage='build-complete', timing_windows=0, performance_accepted=False)
        save(self.output/'status.json', self.state)
        return 0


def payload_file(payload, relative, sha256):
    relative = Path(relative)
    require(not relative.is_absolute() and '..' not in relative.parts, 'evidence path is not relative to payload')
    path = payload/relative
    require(path.is_file() and path.resolve() == path, 'payload evidence is missing or aliased: '+str(relative))
    require(framework.digest(path) == sha256, 'payload evidence bytes differ: '+str(relative))
    return path


def verified_cache_evidence(payload, receipt, role):
    manifest = read(payload_file(payload, 'builds/'+role+'/manifest.json', receipt['build_manifests'][role]))
    pin = SOURCES[role]
    require(manifest['source'] == dict(head=pin['sha'], tree=pin['tree'], dirty=False)
            and manifest['complete'] is True and manifest['extra_inputs_complete'] is True,
            role+': cache evidence belongs to an incomplete or different source')
    require(manifest['profile'] == receipt['profile'] and manifest['compiler_elf'] == receipt['compiler_elf']
            and manifest['build_anchors'] == receipt['build_anchors'][role], role+': cache build identity differs')
    for kind in KINDS:
        item = manifest['binaries'][kind]
        require(dict(path=item['retained_path'], bytes=item['bytes'], sha256=item['sha256']) == receipt['binaries'][role][kind],
                role+': manifest/receipt ELF differs: '+kind)
    binding = manifest['retained_link_inputs']
    require(binding == receipt['link_inputs'][role] and binding['complete'] is True
            and binding['path'] == 'builds/'+role+'/link-inputs.json', role+': link closure binding differs')
    ledger = read(payload_file(payload, binding['path'], binding['sha256']))
    require(ledger['schema'] == 'pr158-stock-link-inputs-v1' and ledger['role'] == role
            and ledger['target'] == manifest['build_anchors']['target_root'] and ledger['complete'] is True,
            role+': retained link closure is incomplete or belongs to another arm')
    provenance = read(HERE/'cache-oracles/provenance.json')
    cache = manifest['cache_oracles']
    require(cache == receipt['cache_oracles'][role] and cache['complete'] is True
            and cache['provenance_sha256'] == framework.digest(HERE/'cache-oracles/provenance.json')
            and set(cache['cases']) == {'embedded','tcp'}, role+': optimized cache correctness is incomplete')
    server = manifest['binaries']['server']
    original_output = Path(server['path']).parents[len(Path(server['retained_path']).parts)-1]
    directories = sorted({str(Path(p).parent) for a in manifest['artifacts'] for p in a['filenames']})
    for kind, case in cache['cases'].items():
        label = 'cache-'+kind+'-oracle'
        binary = manifest['binaries'][label]
        exact = provenance['exact_tests'][kind]
        require(case['passed'] is True and case['exact'] == exact and case['elf_sha256'] == binary['sha256']
                and case['server_sha256'] == server['sha256'], role+': cache case/ELF identity differs')
        names = provenance['direct_externs'][kind]
        selected = {name:str(stock_inputs.select_runtime_rlib(manifest, name, ledger['target'])) for name in names}
        require(binary['linked_rlibs'] == {name:manifest['linked_rlibs'][name]['sha256'] for name in names},
                role+': cache direct rlib hashes differ')
        for name, source in selected.items():
            linked = manifest['linked_rlibs'][name]
            rows = [row for row in ledger['files'] if source in row['source_paths']]
            require(linked['source_path'] == source and len(rows) == 1
                    and all(rows[0][key] == linked[key] for key in ('bytes','sha256'))
                    and rows[0]['path'] == linked['retained_path'], role+': cache rlib is outside the retained runtime closure')

        def command(phase, argv):
            paths = list((payload/'commands').glob('*-'+role+'-'+label+'-'+phase+'.json'))
            require(len(paths) == 1 and paths[0].resolve() == paths[0], role+': ambiguous cache command evidence')
            meta = read(paths[0])
            require(meta['command'] == argv and meta['exit'] == 0 and meta['timeout'] is False
                    and meta['quiescent'] is True, role+': cache command did not finish cleanly')
            stdout = payload_file(payload, meta['stdout']['path'], meta['stdout']['sha256'])
            require(stdout == paths[0].with_suffix('.stdout') and stdout.stat().st_size == meta['stdout']['bytes'],
                    role+': cache command stdout identity differs')
            return meta, stdout

        link, _ = command('link', binary['actual_command'])
        argv = [receipt['compiler_elf']['path'], '--test', *contracts.DRIVER_FLAGS,
                '--crate-name', 'pr158_cache_'+kind+'_oracle']
        argv += [x for directory in directories for x in ('-L', 'dependency='+directory)]
        argv += [x for name, source in selected.items() for x in ('--extern', name+'='+source)]
        argv += [str(Path(link['cwd'])/'tools/research/pr158_typed_lifecycle/cache-oracles'/(kind+'.rs')),
                 '-o', binary['source_path']]
        require(binary['actual_command'] == argv, role+': cache oracle did not use the original optimized test flags/runtime inputs')
        for phase, key, arguments in (
                ('list', 'listing', ['--list','--format','terse']),
                ('exact', 'output', [exact,'--exact','--test-threads=1','--nocapture','--color','never'])):
            meta, stdout = command(phase, [binary['path'], *arguments])
            require(meta['command_environment'] == dict(NAZO_SERVER_UNDER_TEST=server['path'],
                    NAZO_TEST_DATA_ROOT=str(original_output/'oracle-data'/role/kind)), role+': cache command used another arm server/data')
            evidence = payload_file(payload, case[key+'_path'], case[key+'_sha256'])
            require(evidence == stdout, role+': cache '+key+' belongs to another command or arm')
            text = evidence.read_text()
            if phase == 'list':
                require(text.splitlines().count(exact+': test') == 1, role+': cache exact name is missing or ambiguous')
            else:
                require(text.count('test result: ok. 1 passed; 0 failed; 0 ignored;') == 1,
                        role+': cache exact did not execute one passing test')


def verified_payload(payload, review):
    config = frozen()
    payload = payload.resolve()
    receipt = read(payload/'receipt.json')
    require(receipt['schema'] == 'pr158-typed-lifecycle-frozen-elf-v2', 'unknown payload')
    require(receipt['controller_inputs'] == input_identities(), 'helper changed after build freeze')
    require({r:{k:s[k] for k in ('sha','tree')} for r,s in receipt['sources'].items()} == SOURCES, 'payload source pair differs')
    require(receipt['profile'] == contracts.PROFILE and receipt['performance_accepted'] is False, 'profile/acceptance differs')
    require(receipt['architecture'] == 'x86_64', 'payload architecture differs from this frozen study')
    anchors = receipt['build_anchors']
    require(all(len({anchors[r][key] for r in SOURCES}) == 2 for key in ('source_root','target_root')), 'arms share a build root')
    require(all(anchors[r]['first_party_artifacts'] and all(a['fresh'] is False for a in anchors[r]['first_party_artifacts']) for r in SOURCES), 'first-party cache reuse')
    require(review['schema'] == 'pr158-typed-lifecycle-measure-review-v1' and review['decision'] == 'PASS_FOR_MEASUREMENT', 'input/correctness review is pending')
    require(review['payload_receipt_sha256'] == framework.digest(payload/'receipt.json'), 'review binds another payload')
    require(review['actual_default_profile_and_fresh_inputs_reviewed'] is True and review['reviewed_by'].strip() and review['reviewed_at'].strip(), 'actual input review missing')
    manifests = {}
    for role, pin in SOURCES.items():
        gate = review['source_correctness'][role]
        require(all(gate[k] == pin[k] for k in ('sha','tree')) and gate['passed'] is True and gate['evidence'].strip(), role+': source correctness evidence missing')
        verified_cache_evidence(payload, receipt, role)
        records = {}
        for kind in KINDS:
            record = receipt['binaries'][role][kind]
            path = payload/record['path']
            require(not path.is_symlink() and path.resolve().is_relative_to(payload), 'ELF escaped payload')
            require(path.stat().st_size == record['bytes'] and framework.digest(path) == record['sha256'], 'ELF byte identity mismatch')
            with path.open('rb') as stream:
                header = stream.read(20)
            require(header[:6] == b'\x7fELF\x02\x01' and int.from_bytes(header[18:20], 'little') == 62,
                    'expected a Linux x86_64 ELF payload')
            if not os.access(path, os.X_OK):
                path.chmod(path.stat().st_mode | 0o111)
            records[kind] = dict(record, path=str(path))
        manifests[role] = dict(source=dict(head=pin['sha'], tree=pin['tree'], dirty=False), binaries=records)
    require(os.path.samefile(manifests['baseline']['binaries']['wire-driver']['path'], manifests['candidate']['binaries']['wire-driver']['path']), 'one shared wire ELF required')
    return config, receipt, manifests


def measured_topology():
    require(os.uname().machine == 'x86_64', 'frozen x86_64 ELF payload requires the same execution architecture')
    topology = framework.topology()
    require(len(topology['allowed']) >= 4 and topology['disjoint_physical_cores'], 'need >=4 logical CPUs in known disjoint physical groups; no 9-CPU fallback or repinning')
    root = Path('/sys/fs/cgroup').resolve()
    memberships = [line.split('::', 1)[1] for line in Path('/proc/self/cgroup').read_text().splitlines() if line.startswith('0::')]
    require(len(memberships) == 1, 'unified cgroup membership is unresolved')
    member = (root/memberships[0].lstrip('/')).resolve()
    require(member.is_relative_to(root) and member.is_dir(), 'cgroup membership cannot be mapped to the visible hierarchy')
    ancestors = {member, *[p for p in member.parents if p.is_relative_to(root)]}
    observed = framework.memory_limits()['cgroups']
    records, finite = {}, []
    for path in sorted(ancestors):
        value = observed.get(str(path), {}).get('cpu.max')
        if value is None:
            continue  # An undelegated node inherits its visible ancestor's cap.
        require(isinstance(value, str), 'CPU quota could not be read')
        quota, period = value.split()
        require(int(period) > 0 and (quota == 'max' or int(quota) > 0), 'invalid CPU quota evidence')
        capacity = None if quota == 'max' else int(quota)/int(period)
        records[str(path)] = dict(raw=value, cpu_equivalents=capacity)
        if capacity is not None:
            finite.append(capacity)
    require(bool(records), 'no CPU quota evidence for the mapped member or visible ancestors')
    tightest = min(finite) if finite else None
    topology['cpu_max'] = dict(member=str(member), observed_ancestors=records,
                              tightest_visible_cpu_equivalents=tightest)
    require(tightest is None or tightest >= len(topology['allowed']), 'visible affinity exceeds the tightest visible cgroup CPU capacity')
    topology['tcp_client_pins'] = {str(n):[topology['client_cpus'][i % len(topology['client_cpus'])] for i in range(n)] for n in (1,4)}
    return topology


def start_ticks(pid):
    return int((Path('/proc')/str(pid)/'stat').read_text().rsplit(') ', 1)[1].split()[19])


def directory_identity(path):
    record = Path(path).stat()
    return dict(device=record.st_dev, inode=record.st_ino)


def validate_launch(plan, plan_path, plan_sha256):
    """Close the private entry to incomplete plans without a second supervisor."""
    require(plan['budget_seconds'] == frozen()['measurement_budget_seconds'], 'unfrozen measurement budget')
    require(set(plan['driver_environment']) <= DRIVER_OS_ENV
            and all(isinstance(v, str) for v in plan['driver_environment'].values()), 'unplanned driver environment')
    output, work, storage = (Path(plan[name]).resolve() for name in ('output', 'work', 'storage'))
    require(plan_path == output/'plan.json' and storage == work/'storage', 'plan/output/storage ownership mismatch')
    require(not output.is_relative_to(work) and not work.is_relative_to(output), 'owned work/output paths overlap')
    require(plan['directories'] == {k:directory_identity(p) for k,p in [('output',output),('work',work),('storage',storage)]}, 'owned directory incarnation changed')
    owner = plan['owner']
    require(os.getppid() == owner['pid'] and start_ticks(owner['pid']) == owner['start_ticks'], 'measurement child lacks its original outer owner')
    require(os.getpid() == os.getpgrp() == os.getsid(0), 'measurement child is not the owned session leader')
    for fd, name in [(1, 'runner.stdout.log'), (2, 'runner.stderr.log')]:
        opened, expected = os.fstat(fd), (output/name).stat()
        require((opened.st_dev, opened.st_ino) == (expected.st_dev, expected.st_ino), 'measurement bypassed owned output handles')
    execution = read(output/'owned-execution.json')
    launch = execution['runner']
    require(execution['plan_sha256'] == plan_sha256 and launch['spawn_attempted'] is True
            and launch['owned_group'] in (None, os.getpid()) and execution['complete'] is False,
            'measurement child lacks a matching in-progress owned launch')

    validate_held_lock(plan['lock'])


@contextlib.contextmanager
def retaining_directory(options, output, label):
    directory = Path(tempfile.mkdtemp(dir=options.storage))
    try:
        yield directory
    except BaseException as error:
        save(output/'retained-failures'/(label+'.json'), dict(path=str(directory), failure=repr(error), outer_quiescence_required=True))
        raise
    else:
        measurement.archive_cell(directory, output/'raw'/label, failed=False)


def measure_child(plan_path, expected_sha):
    require(framework.digest(plan_path) == expected_sha, 'measurement plan changed')
    plan = read(plan_path)
    config = frozen()
    require(plan['schema'] == 'pr158-typed-lifecycle-ordinary-measure-v1'
            and plan['performance_accepted'] is False, 'measurement scope changed')
    require(plan['config'] == config and plan['cells'] == cells()
            and plan['schedule'] == contracts.balanced_schedule(cells()), 'measurement schedule changed')
    require(plan['aa_limits'] == {k:list(v) for k,v in contracts.AA_LIMITS.items()}
            and plan['ab_review_alerts'] == contracts.AB_ALERTS
            and plan['pairs_per_phase'] == 4 and plan['maximum_windows'] == 240,
            'original qualification or review rules changed')
    validate_launch(plan, plan_path, expected_sha)
    require(framework.digest(plan['review_path']) == plan['review_sha256'], 'input review changed')
    config, receipt, manifests = verified_payload(Path(plan['payload_path']), read(plan['review_path']))
    require(plan['sources'] == receipt['sources'] and plan['receipt_sha256'] == framework.digest(Path(plan['payload_path'])/'receipt.json'), 'source/ELF binding changed')
    require(plan['binaries'] == {r:{k:v['sha256'] for k,v in m['binaries'].items()} for r,m in manifests.items()},
            'measurement binary ledger changed')
    require(measured_topology() == plan['topology'], 'topology changed after freeze')
    output = Path(plan['output'])
    study = SimpleNamespace(output=output, storage=Path(plan['storage']), args=SimpleNamespace(budget_seconds=plan['budget_seconds']),
        started=time.monotonic(), state=dict(status='running', performance_accepted=False), plan=plan, topology=plan['topology'],
        plan_sha256=expected_sha, manifests=manifests, rows={})
    study.remaining = lambda: framework.Study.remaining(study)
    os.environ.clear()
    os.environ.update(plan['driver_environment'])
    os.sched_setaffinity(0, study.topology['client_cpus'])
    measurement.cell_directory = retaining_directory
    for sig in (signal.SIGINT, signal.SIGTERM):
        signal.signal(sig, lambda signum, frame: (_ for _ in ()).throw(InterruptedError(str(signum))))
    aa = framework.Study.phase(study, 'aa', measurement)
    eligible = {r['cell']['id'] for r in aa if not r['aa_reasons']}
    save(output/'aa-eligibility.json', dict(eligible=sorted(eligible), rejected={r['cell']['id']:r['aa_reasons'] for r in aa if r['aa_reasons']}, all_aa_before_ab=True, retry=False))
    ab = framework.Study.phase(study, 'ab', measurement, eligible)
    result = dict(status='COMPLETE_DESCRIPTIVE_ONLY' if len(eligible) == 15 and all(r['valid'] for r in ab) else 'HOLD_PARTIAL_OR_AA',
        performance_accepted=False, observed_rows={phase:len(rows) for phase,rows in study.rows.items()},
        original_ab_review_alerts={r['cell']['id']:r['review_alerts'] for r in ab},
        tail_insufficient=[r['cell']['id'] for r in ab if r['aa_eligible'] and not r['tail_sample_target_met']],
        note='Original AA gates and AB alerts only. No single-noise cancellation, AA subtraction, retries, replacements or automatic adoption.')
    save(output/'result.json', result)
    study.state.update(status=result['status'], stage='measure-complete', performance_accepted=False)
    save(output/'status.json', study.state)
    return 0


def measure(args):
    config, receipt, manifests = verified_payload(args.payload, read(args.review))
    topology = measured_topology()
    output, work = args.output.resolve(), args.work.resolve()
    require(not output.is_relative_to(work) and not work.is_relative_to(output), 'owned work/output paths overlap')
    output.mkdir(parents=True, exist_ok=False)
    work.mkdir(parents=True, exist_ok=False)
    storage = work/'storage'
    storage.mkdir()
    plan = dict(schema='pr158-typed-lifecycle-ordinary-measure-v1', config=config, sources=receipt['sources'],
        cells=cells(), schedule=contracts.balanced_schedule(cells()), aa_limits={k:list(v) for k,v in contracts.AA_LIMITS.items()},
        ab_review_alerts=contracts.AB_ALERTS, pairs_per_phase=4, maximum_windows=240,
        payload_path=str(args.payload.resolve()), receipt_sha256=framework.digest(args.payload/'receipt.json'),
        review_path=str(args.review.resolve()), review_sha256=framework.digest(args.review), topology=topology,
        output=str(output), work=str(work), storage=str(storage), lock=args.lock_identity,
        directories={k:directory_identity(p) for k,p in [('output',output),('work',work),('storage',storage)]},
        owner=dict(pid=os.getpid(), start_ticks=start_ticks(os.getpid())),
        driver_environment={k:v for k,v in os.environ.items() if k in DRIVER_OS_ENV},
        budget_seconds=config['measurement_budget_seconds'],
        build_host=receipt['build_topology'], measured_host=dict(uname=list(os.uname()), resources=framework.memory_limits()),
        binaries={r:{k:v['sha256'] for k,v in m['binaries'].items()} for r,m in manifests.items()}, performance_accepted=False)
    save(output/'plan.json', plan)
    execution = dict(complete=False, performance_accepted=False, plan_sha256=framework.digest(output/'plan.json'))
    checkpoint = lambda: owner_signals.checkpoint(
        args.owner_signals, execution, lambda: save(output/'owned-execution.json', execution))
    checkpoint()
    try:
        owner_signals.run_owned(args.owner_signals, [sys.executable, '-B', str(HERE/'study.py'), '_measure-child', '--plan', str(output/'plan.json'),
            '--expected-plan-sha256', execution['plan_sha256']], ROOT, output, checkpoint, execution,
            time.monotonic()+config['measurement_budget_seconds'])
        require(framework.digest(output/'plan.json') == execution['plan_sha256'], 'frozen plan changed')
        verified_payload(args.payload, read(args.review))
        execution['complete'] = True
    finally:
        quiet = owner_signals.group_absent(execution.get('runner', {}).get('owned_group'))
        execution['outer_group_absent'] = quiet
        execution['complete'] = execution['complete'] and quiet and not args.owner_signals.pending
        checkpoint()
        if quiet:
            for pointer in (output/'measurements').glob('*/*/retained-failures/*.json'):
                directory = Path(read(pointer)['path']).resolve()
                require(directory.is_relative_to(storage) and directory.is_dir(), 'failed evidence escaped owned storage')
                destination = output/'joined-failure-evidence'/pointer.relative_to(output/'measurements').with_suffix('')
                measurement.archive_cell(directory, destination, failed=True)
        require(quiet, 'owned measurement group is not quiescent')
    args.owner_signals.deliver()
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='mode', required=True)
    for name in ('build', 'measure'):
        command = sub.add_parser(name)
        for key in ('output','work','lock-path'):
            command.add_argument('--'+key, type=Path, required=True)
        command.add_argument('--expected-lock-inode', type=int)
        if name == 'measure':
            command.add_argument('--payload', type=Path, required=True)
            command.add_argument('--review', type=Path, required=True)
    command = sub.add_parser('_measure-child')
    command.add_argument('--plan', type=Path, required=True)
    command.add_argument('--expected-plan-sha256', required=True)
    args = parser.parse_args()
    if args.mode == '_measure-child':
        return measure_child(args.plan.resolve(), args.expected_plan_sha256)
    with owner_signals.Guard() as guard, heavy_lock(args.lock_path, args.expected_lock_inode) as identity:
        args.lock_identity = identity
        args.owner_signals = guard
        if args.mode == 'measure':
            return measure(args)
        config = frozen()
        require(not args.output.resolve().is_relative_to(args.work.resolve())
                and not args.work.resolve().is_relative_to(args.output.resolve()), 'owned work/output paths overlap')
        args.build_jobs = config['build_jobs']
        args.budget_seconds = config['build_budget_seconds']
        args.comparison = 'paired-commands-request'
        study = Build(args)
        try:
            result = study.run()
            guard.deliver()
            return result
        except BaseException as error:
            study.state.update(status='HOLD_BUILD_FAILED', failure=repr(error), timing_windows=0, performance_accepted=False)
            save(study.output/'status.json', study.state)
            raise


if __name__ == '__main__':
    raise SystemExit(main())
