#!/usr/bin/env python3
"""Run the pinned O0 semantic matrix; never a normal/performance builder.

Each Cargo, libtest or peer invocation is one flat owned process group using the
byte-identical reviewed owned.py. Expected red libtest exit 101 remains a raw
nonzero exit; only the subsequent exact failed-test oracle accepts it.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shlex
import shutil
import signal
import subprocess
import sys
import tarfile
import time

sys.dont_write_bytecode = True
from owned import group_exists, require, run_owned, save

HERE = Path(__file__).resolve().parent
PREFIX = 'tools/research/pr158_timeseries_native_r6_correctness_r1'
WORKFLOW = 'pr158-timeseries-native-r6-correctness-r1.yml'


def pin(path):
    path = Path(path)
    with path.open('rb') as stream:
        return dict(bytes=path.stat().st_size, sha256=hashlib.file_digest(stream, 'sha256').hexdigest())


def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args], timeout=60).decode()


def source_state(repo, plan, red=False):
    candidate = plan['candidate']
    require(git(repo, 'rev-parse', 'HEAD').strip() == candidate['commit'], 'wrong product HEAD')
    require(git(repo, 'rev-parse', 'HEAD^{tree}').strip() == candidate['tree'], 'wrong product tree')
    # A depth-one checkout hides ancestry from rev-list, not the commit header.
    headers = git(repo, 'cat-file', 'commit', 'HEAD').split('\n\n', 1)[0].splitlines()
    parents = [line[len('parent '):] for line in headers if line.startswith('parent ')]
    require(parents == [candidate['parent']], 'wrong composition parent')
    require(not git(repo, 'diff', '--cached', '--name-only').strip(), 'unexpected index mutation')
    require(not git(repo, 'ls-files', '--others', '--exclude-standard').strip(), 'untracked product source')
    changed = git(repo, 'diff', '--name-only', 'HEAD').splitlines()
    require(changed == ([plan['red_variant']['path']] if red else []), 'unexpected materialized source diff')
    files = {}
    for name, expected in plan['product_files'].items():
        if red and name == plan['red_variant']['path']:
            expected = plan['red_variant']['red']
        value = pin(repo/name)
        require(value == {k: expected[k] for k in ['bytes', 'sha256']}, 'source body changed: '+name)
        files[name] = value
    return dict(head=candidate['commit'], head_tree=candidate['tree'], parent=candidate['parent'],
                materialized_changes=changed, source_files=files)


def rustc_commands(path):
    commands = []
    for line in path.read_text().splitlines():
        line = line.strip()
        if not (line.startswith('Running `') and line.endswith('`')):
            continue
        words = shlex.split(line[len('Running `'):-1])
        starts = [i for i, word in enumerate(words) if '=' not in word and Path(word).name == 'rustc']
        if len(starts) == 1:
            commands.append(words[starts[0]:])
    return commands


def codegen(argv):
    values, index = {}, 1
    while index < len(argv):
        word = argv[index]
        option = None
        if word == '-C':
            index += 1
            option = argv[index]
        elif word.startswith('-C'):
            option = word[2:]
        if option is not None:
            name, separator, value = option.partition('=')
            values.setdefault(name, []).append(value if separator else True)
        index += 1
    require(values.get('opt-level', ['0']) == ['0'], 'semantic opt-level is not O0')
    require(values.get('debuginfo', ['0']) == ['0'], 'semantic debug info differs')
    require(values.get('codegen-units') == ['256'], 'semantic CGU differs')
    require(values.get('lto') == ['off'], 'semantic LTO differs')
    require(not {'target-cpu', 'target-feature'} & values.keys(), 'CPU-specialized semantic build')
    return values


def main():
    if not __debug__:
        raise SystemExit('Python -O is unsupported: assertions must remain enabled')
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ['repo', 'harness', 'target', 'output']:
        parser.add_argument('--'+name, type=Path, required=True)
    parser.add_argument('--profile', required=True)
    args = parser.parse_args()
    repo, harness, target, output = [getattr(args, n).resolve() for n in ['repo', 'harness', 'target', 'output']]
    output.mkdir(parents=True, exist_ok=False)
    record = dict(schema='pr158-ts-c776-semantic-execution-v1', profile=args.profile,
                  complete=False, product_performance_execution=False, stages=[], gates=[],
                  error=None, signals=[], quiescent=False, started_unix=time.time())
    closing = False

    def checkpoint():
        save(output/'execution.json', record)

    def interrupted(number, _frame):
        record['signals'].append(dict(signal=number, unix=time.time()))
        if not closing:
            raise InterruptedError('semantic runner received signal '+str(number))

    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)

    def stage(label, command, timeout, expected_exit=0):
        private = output/f'{len(record["stages"]):02d}-{label}'
        private.mkdir(exist_ok=False)
        item = dict(label=label, expected_exit=expected_exit, private=str(private))
        record['stages'].append(item)
        checkpoint()
        try:
            run_owned(command, repo, private, checkpoint, item, time.monotonic()+timeout)
        except ValueError as error:
            # The unchanged generic owner requires exit 0. An expected red
            # libtest remains complete=false there. Accept only its exact raw
            # 101, full reap and group absence; the failed-name oracle follows.
            owner = item.get('runner', {})
            if not (expected_exit == 101 and str(error) == 'runner did not complete cleanly and quiescently'
                    and owner.get('exit_code') == 101 and owner.get('waited') is True
                    and owner.get('quiescent') is True and not owner.get('timed_out')
                    and owner.get('interruption') is None and owner.get('signals') == []):
                raise
            item['generic_exit_zero_rejection_expected'] = str(error)
        owner = item['runner']
        require(owner['exit_code'] == expected_exit and owner['quiescent'] and owner['waited']
                and not owner['timed_out'] and owner['interruption'] is None and not owner['signals'],
                'stage did not meet its raw exit and ownership contract')
        item['stdout'] = dict(path=str(private/'runner.stdout.log'), **pin(private/'runner.stdout.log'))
        item['stderr'] = dict(path=str(private/'runner.stderr.log'), **pin(private/'runner.stderr.log'))
        checkpoint()
        return item

    def text(item, which='stdout'):
        return Path(item[which]['path']).read_text()

    checkpoint()
    try:
        require(HERE == harness/PREFIX, 'helper checkout path differs')
        require(all(p != repo and repo not in p.parents for p in [harness, target, output]),
                'helper/cache/evidence must be outside the product source')
        require(target != output and target not in output.parents and output not in target.parents,
                'target and evidence ownership overlap')
        pins_path = HERE/'helper-pins.json'
        helper_pins = json.loads(pins_path.read_text())
        for name, expected in helper_pins.items():
            require(pin(HERE/name) == {k:expected[k] for k in ['bytes','sha256']}, 'changed helper: '+name)
        require(pin(HERE/WORKFLOW) == pin(harness/'.github/workflows'/WORKFLOW), 'workflow body differs')
        plan = json.loads((HERE/'plan.json').read_text())
        require(args.profile in plan['profiles'], 'unknown semantic profile')
        selection = plan['profiles'][args.profile]
        record.update(helper_commit=git(harness,'rev-parse','HEAD').strip(),
                      helper_pins=pin(pins_path), plan=pin(HERE/'plan.json'),
                      candidate=plan['candidate'], common=plan['common'],
                      actual_helper_sources=helper_pins, selection=selection,
                      source_before_variant=source_state(repo,plan))
        if selection['negative']:
            patch = HERE/'native-fence-production-only.patch'
            require(pin(patch) == {k:plan['red_variant']['patch'][k] for k in ['bytes','sha256']}, 'red patch changed')
            stage('negative-patch-check', ['git','apply','--reverse','--check',str(patch)], 60)
            stage('negative-patch-apply', ['git','apply','--reverse',str(patch)], 60)
        record['source_before'] = source_state(repo,plan,selection['negative'])
        (output/'materialized-source.diff').write_text(git(repo,'diff','--no-ext-diff','--binary','HEAD'))
        for name in tuple(os.environ):
            if name.startswith('CARGO_PROFILE_') or name in [
                    'RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER',
                    'RUSTC_BOOTSTRAP','RUSTC','CARGO_BUILD_TARGET']:
                os.environ.pop(name)
        env = dict(CARGO_TARGET_DIR=str(target), CARGO_INCREMENTAL='0', CARGO_BUILD_JOBS='1',
                   CARGO_PROFILE_DEV_CODEGEN_UNITS='256', CARGO_PROFILE_DEV_DEBUG='0',
                   CARGO_PROFILE_DEV_LTO='off', CARGO_PROFILE_DEV_OPT_LEVEL='0', CARGO_TERM_COLOR='never',
                   TMPDIR=str(output/'owned-temporary-files'))
        (output/'owned-temporary-files').mkdir()
        os.environ.update(env)
        record['environment'] = env
        compiler = stage('rustc-version',['rustc','+1.100.0','-Vv'],60)
        require('release: 1.100.0\n' in text(compiler) and
                'commit-hash: '+plan['rustc_commit']+'\n' in text(compiler), 'wrong compiler')
        metadata_stage = stage('metadata',['cargo','+1.100.0','metadata','--offline','--locked','--format-version=1'],180)
        metadata = json.loads(text(metadata_stage))
        local = [p for p in metadata['packages'] if p['source'] is None and
                 Path(p['manifest_path']).resolve().is_relative_to(repo)]
        require(bool(local), 'no local Cargo producers')
        clean = ['cargo','+1.100.0','clean','--offline','--locked']
        for package in sorted(local,key=lambda p:p['id']):
            clean += ['-p', package['id']]
        stage('local-preclean',clean,180)
        wanted = {g['target'] for g in selection['gates']}
        if 'tcp' in wanted:
            wanted.add('nazo-state-server')
        command = ['cargo','+1.100.0','test','--offline','--locked','-p','nazo-state-server',*selection['feature_args']]
        if 'nazo_state_server' in wanted:
            command.append('--lib')
        for name in ['tcp','embedded_commands']:
            if name in wanted:
                command += ['--test',name]
        command += ['--no-run','--message-format=json-render-diagnostics','-vv']
        build = stage('compile-selected-targets',command,3600)
        messages=[]
        for line in text(build).splitlines():
            try:
                messages.append(json.loads(line))
            except ValueError:
                continue
        finished=[m for m in messages if m.get('reason')=='build-finished']
        require(len(finished)==1 and finished[0]['success'] is True, 'missing unique successful Cargo completion')
        artifacts=[m for m in messages if m.get('reason')=='compiler-artifact']
        local_ids={p['id'] for p in local}
        local_rows=[m for m in artifacts if m['package_id'] in local_ids]
        require(local_rows and all(m['fresh'] is False for m in local_rows), 'reused local producer after preclean')
        record['local_producers']=local_rows
        commands=rustc_commands(Path(build['stderr']['path']))
        identities={}
        for name in sorted(wanted):
            src={'nazo_state_server':'crates/nazo-state-server/src/lib.rs',
                 'nazo-state-server':'crates/nazo-state-server/src/main.rs',
                 'tcp':'crates/nazo-state-server/tests/tcp.rs',
                 'embedded_commands':'crates/nazo-state-server/tests/embedded_commands.rs'}[name]
            found=[m for m in artifacts if m.get('executable') and m['target']['name']==name
                   and Path(m['target']['src_path']).resolve()==repo/src]
            require(len(found)==1,'wrong executable roster: '+name)
            row=found[0]
            require(row['fresh'] is False and sorted(row['features'])==selection['features'],'wrong source features/freshness')
            require(row['profile']==dict(opt_level='0',debuginfo=0,debug_assertions=True,
                                         overflow_checks=True,test=name!='nazo-state-server'), 'wrong semantic profile')
            actual=[argv for argv in commands if '--crate-name' in argv
                    and argv[argv.index('--crate-name')+1]==name.replace('-','_')
                    and ('--test' in argv)==(name!='nazo-state-server')
                    and (src in argv or str(repo/src) in argv)]
            require(len(actual)==1,'missing unique actual rustc command: '+name)
            options=codegen(actual[0])
            binary=Path(row['executable']).resolve(strict=True)
            require(binary.is_relative_to(target),'executable outside owned target')
            with binary.open('rb') as stream:
                require(stream.read(4)==b'\x7fELF','not a real ELF')
            identities[name]=dict(path=str(binary),elf=pin(binary),artifact=row,
                                   actual_rustc_argv=actual[0],codegen=options)
        record['executables']=identities
        # Freeze successful compiler output before the first product oracle, so
        # a later functional failure retains its real machine code as well.
        retained=output/'elf'
        retained.mkdir()
        for name, identity in identities.items():
            destination=retained/name
            shutil.copy2(identity['path'],destination)
            require(pin(destination)==identity['elf'],'retained ELF copy changed')
            identity['retained_path']=str(destination)
        checkpoint()

        def binaries_unchanged(names=None):
            for name in (identities if names is None else names):
                identity=identities[name]
                require(pin(identity['path'])==identity['elf'],'actual ELF changed during gates')

        for index, gate in enumerate(selection['gates']):
            identity=identities[gate['target']]
            exact=['--exact'] if gate['exact'] else []
            used=[gate['target']]+(['nazo-state-server'] if gate['target']=='tcp' else [])
            binaries_unchanged(used)
            listing=stage(f'gate-{index}-list',[identity['path'],gate['selector'],*exact,'--list'],60)
            names=[line[:-len(': test')] for line in text(listing).splitlines() if line.endswith(': test')]
            require(sorted(names)==sorted(gate['names']) and len(names)==gate['count']>0,
                    'zero, extra or changed test names: '+gate['selector'])
            actual=stage(f'gate-{index}',[identity['path'],gate['selector'],*exact,'--test-threads=1','--show-output'],240,gate['expected_exit'])
            stdout=text(actual)
            if gate['expected_exit']:
                require(f"test result: FAILED. 0 passed; {gate['count']} failed; 0 ignored;" in stdout,
                        'wrong negative result counts')
                require(gate['expected_failure_marker'] in stdout,'red failed before the native fence oracle')
            else:
                require(f"test result: ok. {gate['count']} passed; 0 failed; 0 ignored;" in stdout,
                        'wrong positive result counts')
            binaries_unchanged(used)
            record['gates'].append(dict(selection=gate,actual_test_names=names,
                listing_stage=listing['label'],execution_stage=actual['label'],
                actual_exit=actual['runner']['exit_code'],test_elf=identity['elf'],oracle_verified=True))
            checkpoint()
        if selection['peer_kind']:
            binary=identities['nazo-state-server']
            directory=output/'real-peer'
            binaries_unchanged(['nazo-state-server'])
            peer=stage('real-peer',[sys.executable,str(HERE/'probe.py'),'--binary',binary['path'],
                '--binary-sha256',binary['elf']['sha256'],'--kind',selection['peer_kind'],'--output',str(directory)],180)
            result=json.loads((directory/'results.json').read_text())
            checks=[json.loads(line) for line in (directory/'checks.jsonl').read_text().splitlines()]
            require(result['execution_complete'] and result['product_contract_passed']
                    and result['checks']==len(checks)==102 and result['failed_checks']==[]
                    and all(c['passed'] is True for c in checks),'real-peer oracle failed')
            processes=[json.loads((directory/f'node-{i}/process.json').read_text()) for i in range(2)]
            require(all(p['complete'] and p['reaped'] and p['alive_before_stop']
                        and p['signals']==['SIGTERM'] and p['returncode'] in [0,-15] for p in processes),
                    'real peer lifecycle differs')
            record['peer']=dict(stage=peer['label'],result=result,checks=102,processes=processes,
                                checks_file=pin(directory/'checks.jsonl'),wire=pin(directory/'wire-observations.json'))
        if selection.get('h_active_wire'):
            binary=identities['nazo-state-server']
            directory=output/'h-active-wire'
            binaries_unchanged(['nazo-state-server'])
            observed=stage('h-active-wire',[sys.executable,str(HERE/'h-active-wire.py'),
                '--repo',str(repo),'--binary',binary['path'],'--binary-sha256',binary['elf']['sha256'],
                '--output',str(directory)],180)
            result=json.loads((directory/'results.json').read_text())
            require(result['complete'] and result['product_contract_passed'] and result['checks']==28
                    and result['mode']=='memory' and result['protocols']==[2,3]
                    and len(result['rows'])==2 and all(row['complete'] and row['checks']==14 for row in result['rows']),
                    'active public replication exercise failed or changed count')
            require(len(result['server_processes'])==1 and len(result['connections'])==10
                    and len(result['replica_sockets'])==2,'active wire process/socket roster changed')
            process=result['server_processes'][0]
            require(process['waited'] and process['alive_before_stop'] and process['signals']==['SIGTERM']
                    and process['returncode'] in [0,-15] and process['stdout_eof_after_wait']
                    and process['stdout_closed'] and process['owned_group']==observed['runner']['owned_group'],
                    'active wire server lifecycle differs')
            require(all(c['constructed'] and c['socket_closed'] and c['reader_closed'] for c in result['connections'])
                    and all(r['closed'] for r in result['replica_sockets']),'active wire sockets not all closed')
            require(result['binary_before']==binary['elf']==result['binary_after'],'active wire server ELF changed')
            record['h_active_wire']=dict(stage=observed['label'],checks=28,result=result,
                receipt=pin(directory/'results.json'),stages=pin(directory/'stages.jsonl'))
            checkpoint()
        binaries_unchanged()
        for name, identity in identities.items():
            require(pin(identity['retained_path'])==identity['elf'],'retained ELF changed during gates')
        record['source_after']=source_state(repo,plan,selection['negative'])
        require(record['source_after']==record['source_before'],'source changed during execution')
        record['counts']=dict(positive=sum(g['count'] for g in selection['gates'] if g['expected_exit']==0),
                              expected_negative=sum(g['count'] for g in selection['gates'] if g['expected_exit']==101),
                              real_peer=102 if selection['peer_kind'] else 0,
                              active_wire=28 if selection.get('h_active_wire') else 0)
        record['complete']=True
    except BaseException as error:
        record['error']=dict(type=type(error).__name__,message=str(error))
    finally:
        closing=True
        states=[]
        for item in record['stages']:
            owner=item.get('runner',{})
            safe=(not owner.get('spawn_attempted',False) or
                  owner.get('owned_group') is not None and owner.get('waited') is True
                  and owner.get('quiescent') is True and not group_exists(owner['owned_group']))
            states.append(dict(label=item['label'],quiescent=bool(safe)))
        record['owned_group_final_checks']=states
        record['quiescent']=all(x['quiescent'] for x in states)
        if not record['quiescent']:
            record['complete']=False
        record['archive_policy']='quiescent_outputs' if record['quiescent'] else 'top_level_receipt_only'
        record['finished_unix']=time.time()
        checkpoint()
        try:
            selected=[output/'execution.json']
            if record['quiescent']:
                selected=sorted(p for p in output.rglob('*') if p.is_file() and not p.is_symlink())
            save(output/'inventory.json',dict(complete=record['complete'],archive_policy=record['archive_policy'],
                 files=[dict(path=str(p.relative_to(output)),**pin(p)) for p in selected]))
            selected.append(output/'inventory.json')
            archive=output.with_name(output.name+'.tar.gz')
            pending=archive.with_name(archive.name+'.pending')
            with tarfile.open(pending,'w:gz',compresslevel=1) as tar:
                for path in selected:
                    tar.add(path,arcname=str(Path(args.profile)/path.relative_to(output)),recursive=False)
            pending.replace(archive)
            save(output.with_name(output.name+'.archive.json'),dict(profile=args.profile,
                 complete=record['complete'],quiescent=record['quiescent'],archive_policy=record['archive_policy'],**pin(archive)))
        except BaseException as error:
            record['complete']=False
            record['archive_failure']=dict(type=type(error).__name__,message=str(error))
            checkpoint()
    print(json.dumps(dict(profile=args.profile,complete=record['complete'],quiescent=record['quiescent'],
                          counts=record.get('counts'),error=record['error'])),flush=True)
    return 0 if record['complete'] and record['quiescent'] else 1


if __name__=='__main__':
    raise SystemExit(main())
