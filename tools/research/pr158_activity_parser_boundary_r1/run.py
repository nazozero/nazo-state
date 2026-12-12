#!/usr/bin/env python3
"""Two exact c776 Activity boundary leaves; correctness only, no performance.

The reviewed flat owner is byte-identical. Expected historical exit 101 is
accepted only after full ownership cleanup and the four observed wait events
plus the unique target assertion. Watchdogs and other failures never count red.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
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
PREFIX = 'tools/research/pr158_activity_parser_boundary_r1'
WORKFLOW = 'pr158-activity-parser-boundary-r1.yml'


def pin(path):
    path = Path(path)
    with path.open('rb') as stream:
        return dict(bytes=path.stat().st_size, sha256=hashlib.file_digest(stream, 'sha256').hexdigest())


def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args], timeout=60).decode()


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


def source_state(repo, plan, selection=None, private_index=None):
    base = plan['base']
    require(git(repo, 'rev-parse', 'HEAD').strip() == base['commit'], 'wrong source base commit')
    require(git(repo, 'rev-parse', 'HEAD^{tree}').strip() == base['tree'], 'wrong source base tree')
    headers = git(repo, 'cat-file', 'commit', 'HEAD').split('\n\n', 1)[0].splitlines()
    parents = [line[7:] for line in headers if line.startswith('parent ')]
    require(parents == base['parents'], 'wrong actual commit header parents')
    require(not git(repo, 'diff', '--cached', '--name-only').strip(), 'changed source index')
    require(not git(repo, 'ls-files', '--others', '--exclude-standard').strip(), 'untracked source files')
    changed = sorted(git(repo, 'diff', '--name-only', 'HEAD').splitlines())
    require(changed == (sorted(selection['files']) if selection else []), 'unexpected source changes')
    state = dict(base=base, materialized_changes=changed)
    if selection:
        files = {}
        for name, expected in selection['files'].items():
            actual = pin(repo/name)
            require(actual == {k:expected[k] for k in ['bytes','sha256']}, 'changed source body: '+name)
            files[name] = actual
        require(private_index is not None and not private_index.exists(), 'private index already exists')
        env = os.environ | {'GIT_INDEX_FILE': str(private_index)}
        def indexed(*args):
            return subprocess.check_output(['git','-C',str(repo),*args],env=env,timeout=60).decode().strip()
        try:
            indexed('read-tree',base['commit'])
            for name, expected in selection['files'].items():
                blob = indexed('hash-object','-w',str(repo/name))
                require(blob == expected['git_blob'], 'actual source blob differs: '+name)
                indexed('update-index','--add','--cacheinfo','100644,'+blob+','+name)
            tree = indexed('write-tree')
            require(tree == selection['tree'], 'materialized leaf tree differs')
        finally:
            private_index.unlink(missing_ok=True)
        state.update(tree=tree, files=files)
    return state


def check_case_observations(stdout, observation):
    found = re.findall(
        r'^parse-boundary-case mode=(ALL|WRITE) partial=(false|true) '
        r'observation=(Acknowledged|WaitingForPreviousActivity) '
        r'replies_and_final_value_verified=true controller_joined=true peers_dropped=true$',
        stdout, re.MULTILINE)
    expected = [(mode, partial, observation) for mode in ['ALL','WRITE'] for partial in ['false','true']]
    require(found == expected, 'missing, reordered or wrong parser-boundary observations')
    return found


def main():
    if not __debug__:
        raise SystemExit('Python -O is unsupported: assertions must remain enabled')
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ['repo','harness','target','output']:
        parser.add_argument('--'+name, type=Path, required=True)
    parser.add_argument('--leaf', choices=['common','retention'], required=True)
    args = parser.parse_args()
    repo, harness, target, output = [getattr(args,n).resolve() for n in ['repo','harness','target','output']]
    output.mkdir(parents=True, exist_ok=False)
    record = dict(schema='pr158-activity-parser-boundary-v1', leaf=args.leaf, complete=False,
                  product_performance_execution=False, stages=[], gates=[], error=None, signals=[],
                  quiescent=False, started_unix=time.time())
    closing = False

    def checkpoint():
        save(output/'execution.json',record)

    def interrupted(number,_frame):
        record['signals'].append(dict(signal=number,unix=time.time()))
        if not closing:
            raise InterruptedError('Activity boundary runner received signal '+str(number))

    signal.signal(signal.SIGTERM,interrupted)
    signal.signal(signal.SIGINT,interrupted)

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
        require(HERE == harness/PREFIX, 'wrong helper checkout path')
        require(all(p != repo and repo not in p.parents for p in [harness,target,output]),
                'helper/cache/evidence overlap product source')
        require(target != output and target not in output.parents and output not in target.parents,
                'target and evidence overlap')
        helper_path = HERE/'helper-pins.json'
        helper_pins = json.loads(helper_path.read_text())
        for name, expected in helper_pins.items():
            require(pin(HERE/name) == expected, 'changed helper source: '+name)
        require(pin(HERE/WORKFLOW) == pin(harness/'.github/workflows'/WORKFLOW), 'workflow body differs')
        plan = json.loads((HERE/'plan.json').read_text())
        selection = plan['leaves'][args.leaf]
        record.update(helper_commit=git(harness,'rev-parse','HEAD').strip(),
                      helper_pins=pin(helper_path), actual_helper_sources=helper_pins,
                      plan=pin(HERE/'plan.json'), selection=selection,
                      source_base=source_state(repo,plan))
        for index, name in enumerate(selection['patches']):
            patch = HERE/name
            stage(f'patch-{index}-check',['git','apply','--check',str(patch)],60)
            stage(f'patch-{index}-apply',['git','apply',str(patch)],60)
        record['source_before'] = source_state(repo,plan,selection,output/'source-before.index')
        (output/'materialized-source.diff').write_text(git(repo,'diff','--no-ext-diff','--binary','HEAD'))
        for name in selection['files']:
            destination = output/'materialized-source'/name
            destination.parent.mkdir(parents=True,exist_ok=True)
            shutil.copy2(repo/name,destination)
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
            clean += ['-p',package['id']]
        stage('local-preclean',clean,180)
        command = ['cargo','+1.100.0','test','--offline','--locked','-p','nazo-state-server',
                   '--lib','--no-run','--message-format=json-render-diagnostics','-vv']
        build = stage('compile-libtest',command,3600)
        messages = []
        for line in text(build).splitlines():
            try:
                messages.append(json.loads(line))
            except ValueError:
                continue
        finished = [m for m in messages if m.get('reason') == 'build-finished']
        require(len(finished) == 1 and finished[0]['success'] is True, 'missing Cargo completion')
        artifacts = [m for m in messages if m.get('reason') == 'compiler-artifact']
        local_ids = {p['id'] for p in local}
        local_rows = [m for m in artifacts if m['package_id'] in local_ids]
        require(local_rows and all(m['fresh'] is False for m in local_rows), 'reused local producer')
        record['local_producers'] = local_rows
        src = 'crates/nazo-state-server/src/lib.rs'
        found = [m for m in artifacts if m.get('executable') and m['target']['name'] == 'nazo_state_server'
                 and Path(m['target']['src_path']).resolve() == repo/src]
        require(len(found) == 1, 'wrong actual libtest executable roster')
        row = found[0]
        require(row['fresh'] is False and sorted(row['features']) == plan['features'],
                'wrong actual feature closure or cached libtest')
        require(row['profile'] == dict(opt_level='0',debuginfo=0,debug_assertions=True,
                                        overflow_checks=True,test=True), 'wrong semantic profile')
        commands = rustc_commands(Path(build['stderr']['path']))
        actual = [argv for argv in commands if '--crate-name' in argv
                  and argv[argv.index('--crate-name')+1] == 'nazo_state_server' and '--test' in argv
                  and (src in argv or str(repo/src) in argv)]
        require(len(actual) == 1, 'missing unique actual rustc command')
        options = codegen(actual[0])
        binary = Path(row['executable']).resolve(strict=True)
        require(binary.is_relative_to(target),'ELF outside owned target')
        with binary.open('rb') as stream:
            require(stream.read(4) == b'\x7fELF','not a real ELF')
        identity = dict(path=str(binary),elf=pin(binary),artifact=row,
                        actual_rustc_argv=actual[0],codegen=options)
        retained = output/'elf'
        retained.mkdir()
        shutil.copy2(binary,retained/'nazo-state-server-libtest')
        require(pin(retained/'nazo-state-server-libtest') == identity['elf'],'retained ELF changed')
        identity['retained_path'] = str(retained/'nazo-state-server-libtest')
        record['executable'] = identity
        checkpoint()
        listing = stage('complete-turn-roster',[str(binary),'turn_admission_tests::turn_','--list'],60)
        names = [line[:-len(': test')] for line in text(listing).splitlines() if line.endswith(': test')]
        require(sorted(names) == sorted(g['name'] for g in selection['gates']) and len(names) == 9,
                'wrong complete nine-test turn roster')
        for index, gate in enumerate(selection['gates']):
            require(pin(binary) == identity['elf'],'actual ELF changed before gate')
            listing = stage(f'gate-{index}-list',[str(binary),gate['name'],'--exact','--list'],60)
            names = [line[:-len(': test')] for line in text(listing).splitlines() if line.endswith(': test')]
            require(names == [gate['name']],'zero, extra or changed exact test')
            actual = stage(f'gate-{index}',[str(binary),gate['name'],'--exact',
                           '--test-threads=1','--show-output'],120,gate['expected_exit'])
            stdout = text(actual)
            observations = None
            if gate['new_oracle']:
                observations = check_case_observations(stdout,gate['observation'])
            if gate['expected_exit'] == 101:
                require('test result: FAILED. 0 passed; 1 failed; 0 ignored;' in stdout,
                        'wrong negative test count')
                marker = 'assertion `left == right` failed: '+plan['target_assertion']
                require(stdout.count(marker) == 1,'missing unique target assert')
                panics = [line for line in stdout.splitlines() if 'panicked at ' in line]
                require(len(panics) == 1 and "thread '"+gate['name']+"'" in panics[0],
                        'negative had an extra or different panic')
                require('infrastructure produced neither' not in stdout,'watchdog cannot satisfy red')
                require('  left: [WaitingForPreviousActivity, WaitingForPreviousActivity, '
                        'WaitingForPreviousActivity, WaitingForPreviousActivity]' in stdout,
                        'negative was not all four actual wait observations')
            else:
                require('test result: ok. 1 passed; 0 failed; 0 ignored;' in stdout,
                        'wrong positive test count')
            require(pin(binary) == identity['elf'],'actual ELF changed after gate')
            record['gates'].append(dict(selection=gate,actual_test_names=names,
                execution_stage=actual['label'],actual_exit=actual['runner']['exit_code'],
                test_elf=identity['elf'],observations=observations,oracle_verified=True))
            checkpoint()
        record['source_after'] = source_state(repo,plan,selection,output/'source-after.index')
        require(record['source_before'] == record['source_after'],'source changed during gates')
        record['counts'] = dict(positive=sum(g['expected_exit']==0 for g in selection['gates']),
                                expected_negative=sum(g['expected_exit']==101 for g in selection['gates']),
                                parser_boundary_subcases=8)
        record['complete'] = True
    except BaseException as error:
        record['error'] = dict(type=type(error).__name__,message=str(error))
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
                    tar.add(path,arcname=str(Path(args.leaf)/path.relative_to(output)),recursive=False)
            pending.replace(archive)
            save(output.with_name(output.name+'.archive.json'),dict(leaf=args.leaf,
                 complete=record['complete'],quiescent=record['quiescent'],archive_policy=record['archive_policy'],**pin(archive)))
        except BaseException as error:
            record['complete']=False
            record['archive_failure']=dict(type=type(error).__name__,message=str(error))
            checkpoint()
    print(json.dumps(dict(leaf=args.leaf,complete=record['complete'],quiescent=record['quiescent'],
                          counts=record.get('counts'),error=record['error'])),flush=True)
    return 0 if record['complete'] and record['quiescent'] else 1


if __name__=='__main__':
    raise SystemExit(main())
