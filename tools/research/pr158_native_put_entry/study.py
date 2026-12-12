#!/usr/bin/env python3
"""Two-stage, fixed-source adapter around the reviewed global default controller.

build-code compiles once and stops at HOLD. measure consumes those exact ELFs;
it cannot compile. The root-reviewed receipt is an explicit machine-code and
semantic prerequisite, never automatic performance acceptance.
"""
import argparse
from collections import defaultdict
import contextlib
import hashlib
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
import machine
import measurement
import owned

FILES = ('study.py', 'machine.py', 'frozen-study.json', 'provenance.json',
         'framework.py', 'contracts.py', 'driver.rs', 'measurement.py', 'process_metrics.py', 'owned.py')
KINDS = ('server', 'native-driver', 'commands-driver', 'wire-driver')
DRIVER_OS_ENV = frozenset(('PATH', 'LANG', 'LC_ALL', 'TZ', 'TMPDIR'))
P = '891f29c29b688577e89af75128fa0ad25aaea83b'
N = 'b0ed86cabe24c761bcf6df81d4eba8b1385c0b78'
PT = 'ef5ff7c1ec864ba78bc338cf73f31d805bc33613'
NT = '88e5d31bcbc8956659e7b829a8024bd5a1175a61'


def require(value, reason):
    if not value:
        raise ValueError('HOLD: ' + reason)


def read(path):
    return json.loads(Path(path).read_text())


def save(path, value):
    framework.write_json(path, value)


def input_identities():
    return {name: dict(bytes=(HERE/name).stat().st_size, sha256=machine.sha(HERE/name)) for name in FILES}


def frozen():
    config = read(HERE/'frozen-study.json')
    require(config['sources'] == {'baseline': dict(sha=P, tree=PT), 'candidate': dict(sha=N, tree=NT)}, 'only the published frozen P/N pair is permitted')
    require(config['pairs_per_phase'] == 4 and config['maximum_windows'] == 288, 'original four AA and four AB pairs required')
    expected = [[s, 'memory', w] for s in ('native', 'tcp', 'tcp4', 'commands', 'request') for w in ('get', 'set', 'mixed20')]
    expected.append(['request', 'memory', 'queue8192'])
    expected += [['tcp4', 'memory', 'mixed50'], ['request', 'memory', 'mixed50']]
    require(config['cases'] == expected, 'the preregistered 18 cases cannot be replaced or dropped')
    require(config['performance_accepted'] is False, 'execution cannot declare performance acceptance')
    for name, pin in read(HERE/'provenance.json')['files'].items():
        require((HERE/name).stat().st_size == pin['bytes'] and machine.sha(HERE/name) == pin['sha256'], 'reused source changed: '+name)
    return config


def cells(config):
    return [dict(config['cell_parameters'], id=f'{i+1:02}-{surface}-{mode}-{workload}-v32-p16',
                 surface=surface, mode=mode, workload=workload)
            for i, (surface, mode, workload) in enumerate(config['cases'])]


def clean_environment(environment):
    result = dict(environment)
    for key in list(result):
        if (key.startswith(('CARGO_', 'NAZO_')) or 'RUSTFLAGS' in key
                or key in ('RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'RUSTC_BOOTSTRAP', 'RUSTC', 'RUSTDOC', *framework.DRIVER_ENV)):
            result.pop(key)
    return result


class BuildCode(framework.Study):
    def preflight(self):
        config = frozen()
        require(sys.platform == 'linux', 'Linux ELF and process controls required')
        require(os.uname().machine == 'x86_64', 'this frozen machine-code study supports x86_64 only; ARM is HOLD, not an inherited 0x1e8 pass')
        require(not self.git('infra-clean', 'status', '--porcelain'), 'commit the complete helper before execution')
        self.topology = framework.topology()
        sources = {role: contracts.source_contract(ROOT, pin['sha'], final=True, commands=True)
                   for role, pin in config['sources'].items()}
        require(all(sources[r]['tree'] == config['sources'][r]['tree'] for r in sources), 'frozen source tree mismatch')
        self.git('pair-ancestry', 'merge-base', '--is-ancestor', P, N)
        self.plan = dict(schema='native-put-entry-build-code-v1', config=config, sources=sources,
                         topology=self.topology, environment=self.environment, profile=contracts.PROFILE,
                         harness=input_identities(), infra_head=self.git('infra-head', 'rev-parse', 'HEAD'),
                         infra_tree=self.git('infra-tree', 'rev-parse', 'HEAD^{tree}'),
                         github={k:os.environ.get(k) for k in ('GITHUB_RUN_ID', 'GITHUB_RUN_ATTEMPT', 'GITHUB_SHA')},
                         runner_resources=framework.memory_limits(), performance_accepted=False)
        self.plan['source_layout'] = {r:dict(source=str(self.work/'sources'/r), target=str(self.work/'targets'/r)) for r in sources}
        self.plan['build_policy'] = 'Each arm has its own detached source worktree and never-used target; every local first-party artifact must report fresh=false. Only registry source downloads share CARGO_HOME.'
        self.rustc = self.command('rustc-version', ['rustc', '-Vv']).read_text()
        self.cargo = self.command('cargo-version', ['cargo', '-V']).read_text()
        require(self.rustc.startswith('rustc 1.100.0 '), 'Rust 1.100.0 required')
        require('host: x86_64-unknown-linux-gnu\n' in self.rustc, 'the frozen machine-code architecture and actual compiler host differ')
        self.compiler = str(Path(self.command('rustc-real-path', ['rustup', 'which', '--toolchain', '1.100.0', 'rustc']).read_text().strip()).resolve())
        with Path(self.compiler).open('rb') as stream:
            require(stream.read(4) == b'\x7fELF', 'real compiler ELF required')
        require(self.command('compiler-version', [self.compiler, '-Vv']).read_text() == self.rustc, 'compiler and shim differ')
        self.compiler_identity = dict(path=self.compiler, sha256=machine.sha(self.compiler), bytes=Path(self.compiler).stat().st_size)
        self.env['RUSTC'] = self.compiler
        self.environment['RUSTC'] = self.compiler
        self.plan['compiler_elf'] = self.compiler_identity
        save(self.output/'plan.json', self.plan)
        self.plan_sha256 = machine.sha(self.output/'plan.json')
        self.host_snapshot('before-build')

    def build_independent(self, role):
        # Each arm has a distinct source root AND a never-used target. This is
        # stricter than the reused builder's same-path clean-first-party policy.
        self.measured = self.work/'sources'/role
        self.target = self.work/'targets'/role
        require(not self.measured.exists() and not self.target.exists(), 'each source root and target must be new')
        self.measured.parent.mkdir(parents=True, exist_ok=True)
        self.target.parent.mkdir(parents=True, exist_ok=True)
        self.git('worktree-'+role, 'worktree', 'add', '--detach', str(self.measured), self.plan['sources'][role]['sha'])
        self.env = dict(self.env, CARGO_TARGET_DIR=str(self.target))
        self.environment = dict(self.environment, CARGO_TARGET_DIR=str(self.target))
        self.build(role)
        anchors = []
        for record in self.manifests[role]['actual_rustc_commands']:
            inputs = [Path(token) for token in record['argv'] if token.endswith('.rs')]
            require(len(inputs) == 1, role+': one actual rustc source input required')
            path = (self.measured/inputs[0]).resolve()
            require(path.is_relative_to(self.measured), role+': rustc input came from another source root')
            relative = path.relative_to(self.measured).as_posix()
            target = Path(framework.single_option(record['argv'], '--out-dir')).resolve()
            require(target.is_relative_to(self.target), role+': rustc out-dir came from another target')
            anchors.append(dict(crate=record['crate'], kind=record['kind'], source=str(path),
                 git_blob=self.git('source-anchor-'+role+'-'+record['kind'], 'rev-parse', 'HEAD:'+relative, cwd=self.measured),
                 sha256=machine.sha(path), out_dir=str(target)))
        self.manifests[role]['first_party_source_anchors'] = anchors
        save(self.output/'builds'/role/'manifest.json', self.manifests[role])

    def release_arm_target(self, role):
        expected = self.work/'targets'/role
        require(self.target == expected and not expected.is_symlink(), 'refuse non-owned target cleanup')
        # Every producing command has returned and all retained outputs exist.
        for record in [*self.manifests[role]['binaries'].values(), *self.manifests[role]['linked_rlibs'].values()]:
            require(machine.sha(record['path']) == record['sha256'], 'arm artifact changed before target cleanup')
        shutil.rmtree(expected)
        save(self.output/('target-release-'+role+'.json'), dict(path=str(expected), released=True,
             completed_utc=framework.utc(), only_this_arm_owned_target=True))

    def run(self):
        self.preflight()
        self.build_independent('baseline')
        self.shared_wire()
        self.release_arm_target('baseline')
        self.build_independent('candidate')
        self.manifests['candidate']['binaries']['wire-driver'] = self.manifests['baseline']['binaries']['wire-driver']
        save(self.output/'builds'/'candidate'/'manifest.json', self.manifests['candidate'])
        self.validate_builds()
        self.release_arm_target('candidate')
        self.state.update(stage='machine-code', all_builds_completed_utc=framework.utc())
        save(self.output/'status.json', self.state)
        audit = self.output/'audit'
        audit.mkdir()
        result = machine.dossier(self.manifests, audit/'machine', self.plan['config']['machine_gate'], self.remaining)
        payload = self.output/'payload'
        payload.mkdir()
        binaries = {}
        shared = self.manifests['baseline']['binaries']['wire-driver']
        for role, manifest in self.manifests.items():
            binaries[role] = {}
            for kind in KINDS:
                record = manifest['binaries'][kind]
                relative = Path('shared/wire-driver') if kind == 'wire-driver' else Path(role)/kind
                target = payload/relative
                target.parent.mkdir(parents=True, exist_ok=True)
                if not target.exists():
                    os.link(record['path'], target)
                require(machine.sha(target) == record['sha256'], 'retained ELF changed')
                binaries[role][kind] = dict(path=relative.as_posix(), bytes=record['bytes'], sha256=record['sha256'])
            for name in ('manifest.json', 'first-party-rustc.json', 'first-party-rustc.txt', 'cargo-config-discovery.json'):
                shutil.copyfile(self.output/'builds'/role/name, audit/(role+'-'+name))
        require(shared['sha256'] == binaries['candidate']['wire-driver']['sha256'], 'one shared wire ELF required')
        require(input_identities() == self.plan['harness'], 'controller changed while building or inspecting machine code')
        receipt = dict(schema='native-put-entry-frozen-elf-v1', sources=self.plan['sources'],
                       profile=contracts.PROFILE, rustc=self.rustc, cargo=self.cargo,
                       compiler_elf=self.compiler_identity, driver_source_sha256=machine.sha(HERE/'driver.rs'),
                       controller_inputs=self.plan['harness'], binaries=binaries,
                       build_anchors={r:dict(source_root=str(self.work/'sources'/r), target_root=str(self.work/'targets'/r),
                           source_anchors=m['first_party_source_anchors'],
                           first_party_artifacts=[dict(target=a['target']['name'], kind=a['target']['kind'], fresh=a['fresh'])
                               for a in m['artifacts'] if Path(a['manifest_path']).is_relative_to(self.work/'sources'/r)])
                           for r,m in self.manifests.items()},
                       build_topology=self.topology, github=self.plan['github'],
                       build_manifests={r:machine.sha(audit/(r+'-manifest.json')) for r in self.manifests},
                       machine_dossier_sha256=machine.sha(audit/'machine/dossier.json'), machine_gate=result['gate'],
                       all_builds_completed_utc=self.state['all_builds_completed_utc'],
                       retention='Payload contains exact frozen product/driver ELFs. Rlib identities and actual rustc receipts are in the audit; rlib payloads remain only in the original build output and are not needed for measurement.',
                       performance_accepted=False)
        save(payload/'receipt.json', receipt)
        binding = machine.sha(payload/'receipt.json')
        checks = {kind: dict(none_branch_skips_general_frame=False, some_helper_is_out_of_line=False,
                            caller_cost_not_transferred=False, evidence_notes='') for kind in ('server', 'commands-driver')}
        review = dict(schema='native-put-entry-root-review-v1', decision='HOLD', binding_sha256=binding,
                      machine_dossier_sha256=receipt['machine_dossier_sha256'], reviewed_by='', reviewed_at='',
                      code_checks=checks, semantic_oracles={r:dict(sha=s['sha'], tree=s['tree'], passed=False, evidence='') for r,s in receipt['sources'].items()})
        run_id = self.plan['github'].get('GITHUB_RUN_ID')
        review['artifact'] = dict(run_id=run_id, name='native-put-entry-elf-'+run_id) if run_id else None
        save(audit/'review-template.json', review)
        save(audit/'binding.json', dict(receipt_sha256=binding, sources=self.plan['config']['sources'], binaries=binaries,
             necessary_conditions=result['gate'], status='HOLD_PENDING_ROOT_REVIEW', timing_windows=0,
             note='A successful build-code job only means execution completed. No timing or adoption occurred.'))
        shutil.copyfile(self.output/'plan.json', audit/'build-plan.json')
        self.state.update(status='HOLD_PENDING_ROOT_REVIEW', stage='build-code-complete',
                          necessary_conditions_passed=result['gate']['necessary_conditions_passed'], timing_windows=0)
        save(self.output/'status.json', self.state)
        print(json.dumps(dict(status=self.state['status'], necessary_conditions_passed=self.state['necessary_conditions_passed'], binding_sha256=binding, timing_windows=0)))
        return 0


def verified_payload(payload, review):
    config = frozen()
    payload = payload.resolve()
    receipt = read(payload/'receipt.json')
    require(receipt['schema'] == 'native-put-entry-frozen-elf-v1', 'unknown ELF receipt')
    require(receipt['controller_inputs'] == input_identities(), 'controller changed since this build')
    require({r:{k:s[k] for k in ('sha', 'tree')} for r,s in receipt['sources'].items()} == config['sources'], 'payload is not the frozen P/N pair')
    require(receipt['profile'] == contracts.PROFILE and receipt['performance_accepted'] is False, 'invalid default-profile receipt')
    anchors = receipt['build_anchors']
    require(all(len({anchors[r][field] for r in ('baseline','candidate')}) == 2 for field in ('source_root','target_root')), 'source roots and compilation targets must be distinct across arms')
    require(all(anchors[r]['first_party_artifacts'] and all(a['fresh'] is False for a in anchors[r]['first_party_artifacts']) for r in ('baseline','candidate')), 'a first-party compilation artifact was reused')
    require(review['schema'] == 'native-put-entry-root-review-v1' and review['decision'] == 'PASS_FOR_MEASUREMENT', 'explicit root code/semantic review is required')
    require(review['binding_sha256'] == machine.sha(payload/'receipt.json'), 'review is bound to another ELF receipt')
    require(review['machine_dossier_sha256'] == receipt['machine_dossier_sha256'], 'review is bound to another machine-code dossier')
    if review.get('artifact') is not None:
        run_id = str(review['artifact']['run_id'])
        require(run_id.isdecimal() and run_id == str(receipt['github']['GITHUB_RUN_ID'])
                and review['artifact']['name'] == 'native-put-entry-elf-'+run_id,
                'review references a different producing CI run/artifact')
    require(bool(review['reviewed_by'].strip()) and bool(review['reviewed_at'].strip()), 'named and dated review required')
    require(receipt['machine_gate']['necessary_conditions_passed'] is True and not receipt['machine_gate']['failures'], 'missing or failed machine-code necessary conditions')
    for kind in ('server', 'commands-driver'):
        checks = review['code_checks'][kind]
        require(all(checks[k] is True for k in ('none_branch_skips_general_frame', 'some_helper_is_out_of_line', 'caller_cost_not_transferred')) and bool(checks['evidence_notes'].strip()), kind+': actual branches and callers remain unreviewed')
    manifests = {}
    for role, source in receipt['sources'].items():
        oracle = review['semantic_oracles'][role]
        require(oracle['sha'] == source['sha'] and oracle['tree'] == source['tree'] and oracle['passed'] is True and bool(oracle['evidence'].strip()), role+': same-source semantic oracle evidence required')
        records = {}
        for kind in KINDS:
            record = receipt['binaries'][role][kind]
            path = payload/record['path']
            require(not path.is_symlink() and path.resolve().is_relative_to(payload), 'ELF escapes its payload')
            require(path.stat().st_size == record['bytes'] and machine.sha(path) == record['sha256'], role+'/'+kind+': ELF identity mismatch')
            with path.open('rb') as stream:
                require(stream.read(4) == b'\x7fELF', role+'/'+kind+': ELF required')
            # Artifact transport may lose mode bits. Restore execution only after
            # byte identity has been verified; no byte, link or profile rewrite.
            if not os.access(path, os.X_OK):
                path.chmod(path.stat().st_mode | 0o111)
            records[kind] = dict(record, path=str(path))
        manifests[role] = dict(source=dict(head=source['sha'], tree=source['tree'], dirty=False), binaries=records)
    require(os.path.samefile(manifests['baseline']['binaries']['wire-driver']['path'], manifests['candidate']['binaries']['wire-driver']['path']), 'wire driver must be the same ELF inode')
    return receipt, manifests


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
    require(set(plan['clean_driver_environment']) <= DRIVER_OS_ENV
            and all(isinstance(v, str) for v in plan['clean_driver_environment'].values()), 'unplanned driver environment')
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


def headroom(rows, topology, maximum):
    records = []
    for row in rows:
        if not row['surface'].startswith('tcp'):
            continue
        busy = defaultdict(float)
        for index, cpu in enumerate(topology['tcp_client_pins'][str(row['clients'])]):
            busy[cpu] += row['resource_scopes']['client-'+str(index)]['cpu_total_ns'] / (row['seconds'] * 1e9)
        peak = max(busy.values())
        records.append(dict(phase=row['phase'], cell_id=row['cell_id'], block=row['block'], role=row['role'],
                            busy_fraction_by_pin=dict(busy), maximum_busy_fraction=peak,
                            service_improvement_interpretation_hold=peak > maximum))
    return records


@contextlib.contextmanager
def retaining_cell_directory(options, output, label):
    """Keep failures untouched until the outer owner proves group quiescence.

    All frozen cells are Memory. Successful compact evidence uses the unchanged
    archive routine, after run_cell has joined its writers. Failed directories
    are never hashed, archived or removed by this context manager.
    """
    directory = Path(tempfile.mkdtemp(dir=options.storage))
    try:
        yield directory
    except BaseException as error:
        save(output/'retained-failures'/(label+'.json'), dict(path=str(directory), failure=repr(error),
             known_writers_quiescent=False, outer_owned_group_quiescence_required=True))
        raise
    else:
        measurement.archive_cell(directory, output/'raw'/label, failed=False)
    # Even successful storage remains owned by this run; no broad cleanup.


def measurement_child(plan_path, expected_sha256):
    require(machine.sha(plan_path) == expected_sha256, 'measurement plan identity mismatch')
    plan = read(plan_path)
    config = frozen()
    require(plan['config'] == config and plan['cells'] == cells(config) and plan['schedule'] == contracts.balanced_schedule(cells(config)), 'measurement protocol differs from the frozen 18-cell AA/AB plan')
    validate_launch(plan, plan_path, expected_sha256)
    require(machine.sha(plan['review_path']) == plan['review_sha256'], 'review changed after measurement freeze')
    receipt, manifests = verified_payload(Path(plan['payload_path']), read(plan['review_path']))
    require(plan['sources'] == receipt['sources'] and plan['receipt_sha256'] == machine.sha(Path(plan['payload_path'])/'receipt.json'), 'measurement source or ELF receipt identity changed')
    require(measured_topology() == plan['topology'], 'runner topology changed after freeze')
    output = Path(plan['output'])
    args = SimpleNamespace(budget_seconds=plan['budget_seconds'])
    study = SimpleNamespace(output=output, storage=Path(plan['storage']), args=args, started=time.monotonic(),
                            state=dict(status='running', performance_accepted=False), plan=plan, topology=plan['topology'],
                            plan_sha256=machine.sha(plan_path), manifests=manifests, rows={})
    study.remaining = lambda: framework.Study.remaining(study)
    os.environ.clear()
    os.environ.update(plan['clean_driver_environment'])
    os.sched_setaffinity(0, study.topology['client_cpus'])
    measurement.cell_directory = retaining_cell_directory
    for sig in (signal.SIGTERM, signal.SIGINT):
        signal.signal(sig, lambda signum, frame: (_ for _ in ()).throw(InterruptedError(str(signum))))
    aa = framework.Study.phase(study, 'aa', measurement)
    eligible = {r['cell']['id'] for r in aa if not r['aa_reasons']}
    save(output/'aa-eligibility.json', dict(frozen_utc=framework.utc(), plan_sha256=study.plan_sha256,
         eligible=sorted(eligible), rejected={r['cell']['id']:r['aa_reasons'] for r in aa if r['aa_reasons']},
         all_aa_windows_finished_before_any_ab=True, retry=False))
    ab = framework.Study.phase(study, 'ab', measurement, eligible)
    capacity = headroom([row for rows in study.rows.values() for row in rows], study.topology,
                        plan['config']['client_capacity_policy']['maximum_observed_busy_fraction_per_client_pin'])
    save(output/'client-headroom.json', dict(records=capacity, threshold=plan['config']['client_capacity_policy'],
         not_a_bottleneck_proof=True, service_improvement_hold=any(r['service_improvement_interpretation_hold'] for r in capacity)))
    incomplete = [r['cell']['id'] for r in ab if r['aa_eligible'] and not r['valid']]
    hold = len(eligible) != len(aa) or bool(incomplete) or any(r['service_improvement_interpretation_hold'] for r in capacity)
    save(output/'result.json', dict(status='HOLD_PARTIAL_OR_CLIENT_CAPACITY' if hold else 'COMPLETE_DESCRIPTIVE_ONLY',
         performance_accepted=False, aa_eligible=len(eligible), aa_rejected=len(aa)-len(eligible), incomplete_ab=incomplete,
         observed_rows={phase:len(rows) for phase,rows in study.rows.items()},
         tail_insufficient=[r['cell']['id'] for r in ab if r['aa_eligible'] and not r['tail_sample_target_met']],
         original_ab_alerts={r['cell']['id']:r['review_alerts'] for r in ab},
         note='No candidate/parent ratio multiplication, AA subtraction, retry, replacement or cross-host absolute comparison.'))
    # The owner records execution success separately. HOLD remains in result.json.
    return 0


def measure(args):
    config = frozen()
    receipt, manifests = verified_payload(args.payload, read(args.review))
    topology = measured_topology()
    output, work = args.output.resolve(), args.work.resolve()
    require(not output.is_relative_to(work) and not work.is_relative_to(output), 'owned work/output paths must be distinct and non-overlapping')
    output.mkdir(parents=True, exist_ok=False)
    work.mkdir(parents=True, exist_ok=False)
    storage = work/'storage'
    storage.mkdir()
    panel = cells(config)
    # Do not persist inherited credentials: only the driver environment's required
    # ordinary OS values survive into the measurement child.
    environment = {k:v for k,v in clean_environment(os.environ).items() if k in DRIVER_OS_ENV}
    plan = dict(schema='native-put-entry-measure-v1', config=config, sources=receipt['sources'], cells=panel,
                schedule=contracts.balanced_schedule(panel), aa_limits={k:list(v) for k,v in contracts.AA_LIMITS.items()},
                ab_review_alerts=contracts.AB_ALERTS, pairs_per_phase=4, windows_if_all_eligible=288,
                payload_path=str(args.payload.resolve()), receipt_sha256=machine.sha(args.payload/'receipt.json'),
                review_path=str(args.review.resolve()), review_sha256=machine.sha(args.review),
                topology=topology, output=str(output), work=str(work), storage=str(storage),
                directories={k:directory_identity(p) for k,p in [('output',output),('work',work),('storage',storage)]},
                owner=dict(pid=os.getpid(), start_ticks=start_ticks(os.getpid())),
                clean_driver_environment=environment, budget_seconds=config['measurement_budget_seconds'],
                build_host=receipt['build_topology'], measured_host=dict(uname=list(os.uname()), resources=framework.memory_limits()),
                github={k:os.environ.get(k) for k in ('GITHUB_RUN_ID','GITHUB_RUN_ATTEMPT','GITHUB_SHA')},
                binaries={r:{k:v['sha256'] for k,v in m['binaries'].items()} for r,m in manifests.items()},
                performance_accepted=False)
    save(output/'plan.json', plan)
    execution = dict(complete=False, performance_accepted=False, plan_sha256=machine.sha(output/'plan.json'))
    def checkpoint(): save(output/'owned-execution.json', execution)
    checkpoint()
    try:
        owned.run_owned([sys.executable, '-B', str(HERE/'study.py'), '_measure-child', '--plan', str(output/'plan.json'),
                         '--expected-plan-sha256', execution['plan_sha256']],
                        ROOT, output, checkpoint, execution, time.monotonic()+config['measurement_budget_seconds'])
        require(machine.sha(output/'plan.json') == execution['plan_sha256'], 'frozen plan changed')
        verified_payload(args.payload, read(args.review))
        execution['complete'] = True
        print(json.dumps(dict(status=read(output/'result.json')['status'], performance_accepted=False)))
    finally:
        checkpoint()
        if execution.get('runner', {}).get('quiescent') is True:
            # Only now may failed writers' new evidence be hashed/copied. Keep
            # the original owned storage; successful cells were already retained.
            for pointer in (output/'measurements').glob('*/*/retained-failures/*.json'):
                directory = Path(read(pointer)['path']).resolve()
                require(directory.is_relative_to(storage) and directory.is_dir(), 'failed evidence escaped owned storage')
                destination = output/'joined-failure-evidence'/pointer.relative_to(output/'measurements').with_suffix('')
                measurement.archive_cell(directory, destination, failed=True)
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='mode', required=True)
    for name in ('build-code', 'measure'):
        command = sub.add_parser(name)
        command.add_argument('--output', required=True, type=Path)
        command.add_argument('--work', required=True, type=Path)
        if name == 'measure':
            command.add_argument('--payload', required=True, type=Path)
            command.add_argument('--review', required=True, type=Path)
    command = sub.add_parser('_measure-child')
    command.add_argument('--plan', required=True, type=Path)
    command.add_argument('--expected-plan-sha256', required=True)
    args = parser.parse_args()
    if args.mode == 'measure':
        return measure(args)
    if args.mode == '_measure-child':
        return measurement_child(args.plan.resolve(), args.expected_plan_sha256)
    config = frozen()
    args.build_jobs = config['build_jobs']
    args.budget_seconds = config['build_budget_seconds']
    args.comparison = 'paired-commands-request'  # Reused builder links both public Embedded entrypoints.
    study = BuildCode(args)
    try:
        return study.run()
    except BaseException as error:
        study.state.update(status='HOLD_BUILD_OR_CODE_FAILURE', failure=repr(error), timing_windows=0)
        save(study.output/'status.json', study.state)
        raise


if __name__ == '__main__':
    raise SystemExit(main())
