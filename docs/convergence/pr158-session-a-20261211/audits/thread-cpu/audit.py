#!/usr/bin/env python3
"""Recompute thread-CPU correctness evidence from the four original CI ZIPs.

This reads artifacts only. It does not execute Rust or claim the absent ELF
bodies were retained or that these correctness runs establish performance.
"""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import shlex
import zipfile

SOURCES = {
    'parent': ('55f49c7a688c99c9a55ed4b89fd6ca985b916749', 'f7aee29e3ad6d5902eddc9b96eca4b1ab1ba75f2'),
    'candidate': ('3481376b639b873f18705ef82657bb5cc13c8dfd', '8e463fec81ba945c2a8b2a8f8f22cad0ccf00153'),
}
ARTIFACTS = [
    ('full', 'debug', 16545406643, '501bc0a5288c2dc3603fe42526c018cbe8d04f575fda96eef9951cbf8c5dc5e7'),
    ('full', 'optimized', 16545234275, '77153d9981316d6583bf1a26b913f92741a949a74c2541d4a9e9844bc97b3ee0'),
    ('minimal', 'debug', 16544669944, 'c1c542f7eea4f82857691337c32713b074da3024de0a98642517923eed4ec771'),
    ('minimal', 'optimized', 16545492212, 'bd54dfb8efa4b7bf55642f058a0d95ac637bf1b4488cbdad525a6a11c02c0919'),
]
TESTS = ['diagnostics::cpu::contract_tests::'+name for name in (
    'samples_remain_in_legacy_thread_cpu_brackets',
    'samples_measure_this_threads_cpu_work',
    'samples_exclude_another_threads_cpu_work',
)]
FULL = ['cluster', 'default', 'json', 'lua', 'probabilistic', 'replication', 'search', 'sentinel', 'timeseries', 'vector']


def digest(stream):
    return hashlib.file_digest(stream, 'sha256').hexdigest()


def value(reply):
    tag, data = reply
    if tag in ('$', '='):
        return None if data is None else bytes.fromhex(data).decode()
    if tag == ':':
        return int(data)
    if tag == '_':
        return None
    if tag == '%':
        return {value(k): value(v) for k, v in data}
    if tag == '*':
        return None if data is None else [value(x) for x in data]
    return data


def mapping(raw):
    return raw if isinstance(raw, dict) else dict(zip(raw[::2], raw[1::2], strict=True))


def text_info(reply):
    return value(reply).removeprefix('txt:')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--artifacts', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    checks = []
    summary = dict(schema='pr158-a-thread-cpu-artifact-audit-v1', run=48826195356,
                   tool_head='ed8ca4d4372a0a4cd281547f6ff83cb5ce8b1f9b', complete=False,
                   cells=[], checks=checks, limitations=[
                       'O3 uses LTO-off/CGU128/debug0; O0 omits explicit CGU. No default ThinLTO/CGU1 performance result.',
                       'Artifact records SHA256/size/path for 8 test ELFs and 4 service ELFs but contains no ELF bodies. Their byte hashes cannot be independently recomputed from these artifacts.',
                       'Bracket tests assert 1024 real kernel brackets per arm/cell and retain maxima, not every before/sample/after triple. The envelope is evidence for these Linux runners, not a universal kernel equivalence promise.',
                       'The 16 directly pipelined GET replies per protocol case bypass the request recorder. Their assertions ran; raw histogram/commandstats evidence records 23 calls, while raw request records contain only 7 metric GET requests.',
                       'The retained getrusage failure fallback was source-reviewed, but denied/unavailable thread-clock fault injection was not executed. Android and unchanged Windows/other-Unix paths were not executed.',
                       'Protocol controls cover CPU field shape/range/disable behavior, not bit-identical timing values or exact INFO off-CPU-event threshold counts. Write/Sync modes are exercised, but this is not crash-recovery validation.',
                   ])

    def check(condition, name):
        if not condition:
            raise AssertionError(name)
        checks.append(name)

    def actual_compilers(raw, profile, label, required_test):
        selected = []
        for line in raw.splitlines():
            if 'Running `' not in line or not re.search(r'--crate-name (nazo_state|nazo_state_server)(?:\s|$)', line):
                continue
            words = shlex.split(line.split('Running `', 1)[1].rsplit('`', 1)[0])
            crate = words[words.index('--crate-name')+1]
            flags = {}
            for index, word in enumerate(words):
                item = words[index+1] if word == '-C' else word[2:] if word.startswith('-C') else None
                if item is not None:
                    key, _, val = item.partition('=')
                    flags[key] = val or True
            check(flags.get('opt-level', '0') == ('3' if profile == 'optimized' else '0'), label+' '+crate+' actual optimization')
            check(flags.get('debuginfo', '0') == '0', label+' '+crate+' actual debug0')
            check(flags.get('lto') in (None, 'off', 'no') and flags.get('linker-plugin-lto') in (None, 'off', 'no'), label+' '+crate+' no LTO')
            if profile == 'optimized':
                check(flags.get('codegen-units') == '128', label+' '+crate+' actual CGU128')
            for option in ('debug-assertions', 'overflow-checks'):
                expected = {'no', 'off'} if profile == 'optimized' else {'yes', 'on'}
                check(flags.get(option, 'no' if profile == 'optimized' else 'yes') in expected, label+' '+crate+' actual '+option)
            selected.append(dict(crate=crate, test='--test' in words, codegen_units=flags.get('codegen-units'), command=line))
        check(any(c['crate'] == 'nazo_state_server' and c['test'] == required_test for c in selected), label+' required actual service compiler target')
        if required_test:
            check(any(c['crate'] == 'nazo_state' for c in selected), label+' actual native compiler target')
        return selected

    def profile_check(artifact, profile, features, test, label):
        check(artifact['fresh'] is False, label+' fresh=false')
        check(sorted(artifact['features']) == (FULL if features == 'full' else []), label+' compiled features')
        expected = dict(opt_level='3' if profile == 'optimized' else '0', debuginfo=0,
                        debug_assertions=profile == 'debug', overflow_checks=profile == 'debug', test=test)
        check(all(artifact['profile'].get(k) == v for k,v in expected.items()), label+' Cargo actual profile')

    def protocol_check(row, label):
        check(row['passed'] is True and row['complete'] is True and 'error' not in row, label+' completed scenario')
        observed = row['observations']
        check(observed['get_calls'] == 23 and observed['slow_shape'] == 8 and observed['slow_entries'] >= 1, label+' diagnostic observations')
        raw = row['raw']
        records = []
        for item in raw:
            check('response' in item and 'transport_error' not in item, label+' raw transport success')
            records.append(([bytes.fromhex(x).decode() for x in item['request_hex']], item['response']))
        check(sum(command == ['GET', 'metric'] for command, _ in records) == 7, label+' seven individually recorded metric GETs')
        check(any(command == ['HELLO','3'] for command, _ in records) == (row['resp'] == 3), label+' actual RESP negotiation')
        hist = next(mapping(value(reply)) for command,reply in records if command == ['LATENCY','HISTOGRAM','get','set'])
        get = mapping(hist['get'])
        check(get['calls'] == 23 and max(mapping(get['histogram_usec']).values()) == 23, label+' raw 23-call histogram including buffered batch')
        stats = [text_info(reply) for command,reply in records if command == ['INFO','COMMANDSTATS']]
        check('cmdstat_get:calls=23,' in stats[0], label+' raw 23-call commandstats')
        for kind, expected in [('set',(1,2,0)),('incr',(1,0,1))]:
            line = next(line for line in stats[-1].splitlines() if line.startswith('cmdstat_'+kind+':'))
            parsed = dict(part.split('=',1) for part in line.split(':',1)[1].split(','))
            check(tuple(int(parsed[key]) for key in ('calls','rejected_calls','failed_calls')) == expected, label+' raw '+kind+' rejection accounting')
            check(parsed == observed['rejections'][kind], label+' '+kind+' summary matches raw')
        errors = next(text_info(reply) for command,reply in records if command == ['INFO','ERRORSTATS'])
        check(errors == observed['rejections']['errors'] and 'errorstat_ERR:count=3\r\n' in errors and 'errorstat_OOM:count=1\r\n' in errors, label+' raw ERR/OOM accounting')
        hot_replies = [value(reply) for command,reply in records if command == ['HOTKEYS','GET']]
        hot = mapping(hot_replies[0][0])
        net = mapping(hot['by-net-bytes'])
        check(hot == observed['hot'] and hot['tracking-active'] == 0 and hot['sample-ratio'] == 1, label+' raw hotkey observation')
        check(net['hot'] > net['cold'] > 0 and hot['total-net-bytes'] == hot['net-bytes-all-commands-all-slots'], label+' raw hotkey byte totals')
        check(hot_replies[-1] is None, label+' raw hotkey reset')
        tracking = None
        latest_rounds = None
        enabled = []
        disabled = []
        for command,reply in records:
            if command[:2] == ['CONFIG','SET']:
                pairs = dict(zip(command[2::2],command[3::2],strict=True))
                if 'off-cpu-tracking' in pairs:
                    tracking = pairs['off-cpu-tracking']
            if command[0] == 'EVAL':
                match = re.fullmatch(r'local n=0 for i=1,(\d+) do n=n\+i end return n',command[1])
                check(match is not None, label+' recorded real CPU script')
                latest_rounds = int(match[1])
                check(value(reply) == latest_rounds*(latest_rounds+1)//2, label+' raw real CPU script result')
            if command == ['SLOWLOG','GET','-1'] and tracking is not None and latest_rounds is not None:
                rows = value(reply)
                eval_rows = [entry for entry in rows if str(entry[3][0]).lower() == 'eval']
                if not eval_rows:
                    continue
                current = eval_rows[0]
                check(len(current) == 8, label+' raw EVAL slowlog shape')
                if tracking == 'yes' and current[2] >= 20_000:
                    check(0 < current[7] <= current[2], label+' enabled actual CPU within wall')
                    enabled.append(dict(wall_us=current[2],cpu_us=current[7],rounds=latest_rounds))
                if tracking == 'no':
                    check(current[7] == 0, label+' disabled actual CPU zero')
                    disabled.append(dict(wall_us=current[2],cpu_us=current[7],rounds=latest_rounds))
        check(len(enabled) == len(disabled) == 1, label+' one enabled and disabled slow-CPU observation')
        check(enabled[0] == observed['cpu'] and disabled[0]['rounds'] == enabled[0]['rounds'], label+' slow-CPU summary matches raw and same disabled workload')
        return dict(mode=row['mode'],resp=row['resp'],raw_requests=len(raw),enabled=enabled[0],disabled=disabled[0])

    try:
        for features,profile,artifact_id,expected_hash in ARTIFACTS:
            path = args.artifacts/f'thread-cpu-48826195356-1-{features}-{profile}.zip'
            cell = dict(features=features,profile=profile,artifact=artifact_id,artifact_sha256=expected_hash,arms={})
            summary['cells'].append(cell)
            with path.open('rb') as stream:
                check(digest(stream) == expected_hash, path.name+' original artifact SHA256')
            with zipfile.ZipFile(path) as archive:
                names = archive.namelist()
                check(len(names) == len(set(names)) and all(not PurePosixPath(n).is_absolute() and '..' not in PurePosixPath(n).parts for n in names), path.name+' safe unique members')
                read_json = lambda n: json.loads(archive.read(n))
                result = read_json('result.json')
                plan = read_json('pair.json')
                check(result['complete'] is True and result['features'] == features and result['profile'] == profile, path.name+' complete matrix identity')
                check(plan['oracle_blob'] == 'd1a20dc41361bd77d0b1679c6f04addbd75ef1ce', path.name+' common real kernel oracle')
                elf_members = []
                for name in names:
                    if name.endswith('/'):
                        continue
                    with archive.open(name) as stream:
                        if stream.read(4) == b'\x7fELF':
                            elf_members.append(name)
                cell['elf_body_members'] = elf_members
                for arm,(sha,tree) in SOURCES.items():
                    data = result['arms'][arm]
                    label = features+'/'+profile+'/'+arm
                    check(plan[arm] == sha and data['sha'] == sha and data['tree'] == tree, label+' immutable source and tree')
                    manifest = read_json(arm+'/source-manifest.stdout')
                    check(manifest['passed'] is True and manifest['failures'] == [], label+' full immutable manifest')
                    profile_check(data['artifact'],profile,features,True,label+' test')
                    actual_compilers(archive.read(arm+'/build.stderr').decode(),profile,label+' test',True)
                    check(data['binary']['path'] == data['artifact']['executable'] and data['binary']['bytes'] > 0 and re.fullmatch(r'[a-f0-9]{64}',data['binary']['sha256']) is not None, label+' measured test ELF identity only')
                    check([t['name'] for t in data['tests']] == TESTS and all(t['passed'] for t in data['tests']), label+' all three exact kernel tests')
                    roster = archive.read(arm+'/roster.stdout').decode().splitlines()
                    check(all(test+': test' in roster for test in TESTS), label+' compiled test roster')
                    logs = []
                    for index,test in enumerate(TESTS):
                        stem = f'{arm}/exact-{index}'
                        process = read_json(stem+'.process.json')
                        check(process['exit'] == 0 and process['argv'] == [data['artifact']['executable'],test,'--exact','--nocapture','--test-threads=1'], label+' exact actual invocation '+str(index))
                        out = archive.read(stem+'.stdout')
                        err = archive.read(stem+'.stderr')
                        check(b'1 passed; 0 failed;' in out, label+' exactly one kernel test executed '+str(index))
                        check(hashlib.sha256(out).hexdigest() == data['tests'][index]['stdout_sha256'] and hashlib.sha256(err).hexdigest() == data['tests'][index]['stderr_sha256'], label+' original kernel observation hashes '+str(index))
                        logs.append(err.decode())
                    bracket = tuple(map(int,re.search(r'cpu_bracket lower_gap_us=(\d+) upper_gap_us=(\d+)',logs[0]).groups()))
                    work = tuple(map(int,re.search(r'cpu_work measured_us=(\d+) legacy_delta_us=(\d+)',logs[1]).groups()))
                    isolation = tuple(map(int,re.search(r'cpu_isolation caller_us=(\d+) other_us=(\d+)',logs[2]).groups()))
                    check(max(bracket) <= 2,label+' actual maximum bracket envelope')
                    check(work[0] >= 24_000 and work[1] >= 25_000 and abs(work[0]-work[1]) <= 2_000,label+' actual current-thread CPU workload')
                    check(isolation[1] >= 25_000 and isolation[0] < isolation[1]//2,label+' actual other-thread exclusion')
                    observed = dict(source=sha,tree=tree,bracket_max_gap_us=bracket,
                                    cpu_work=dict(measured_us=work[0],legacy_delta_us=work[1],difference_us=abs(work[0]-work[1])),
                                    cpu_isolation=dict(caller_us=isolation[0],other_us=isolation[1]),test_elf_identity=data['binary'])
                    if features == 'full':
                        profile_check(data['server']['artifact'],profile,features,False,label+' service')
                        actual_compilers(archive.read(arm+'/server-build.stderr').decode(),profile,label+' service',False)
                        protocol_bytes = archive.read(arm+'/protocol.json')
                        check(hashlib.sha256(protocol_bytes).hexdigest() == data['protocol']['sha256'],label+' raw protocol JSON hash')
                        rows = json.loads(protocol_bytes)
                        check({(r['mode'],r['resp']) for r in rows} == {(m,v) for m in ('memory','write','sync') for v in (2,3)} and len(rows) == 6,label+' six exact protocol scenarios')
                        observed['protocol'] = [protocol_check(row,label+'/'+row['mode']+'/resp'+str(row['resp'])) for row in rows]
                        observed['server_elf_identity'] = data['server']
                    else:
                        check('server' not in data and 'protocol' not in data,label+' minimal does not claim Lua protocol tests')
                    cell['arms'][arm] = observed
                processes = files = 0
                for name in names:
                    if not name.endswith('.process.json'):
                        continue
                    processes += 1
                    process = read_json(name)
                    check(process['exit'] == 0,path.name+'/'+name+' successful original subprocess')
                    for leaf,identity in process['files'].items():
                        member = str(PurePosixPath(name).parent/leaf)
                        with archive.open(member) as stream:
                            observed_hash = digest(stream)
                        check(observed_hash == identity['sha256'] and archive.getinfo(member).file_size == identity['bytes'],path.name+'/'+member+' original log bytes/hash')
                        files += 1
                cell.update(process_records=processes,verified_process_files=files)
        summary.update(complete=True,exact_kernel_tests=24,asserted_kernel_brackets=8192,
                       protocol_scenarios=24,test_elf_identities=8,service_elf_identities=4,
                       elf_bodies_present=sum(len(c['elf_body_members']) for c in summary['cells']),
                       process_records=sum(c['process_records'] for c in summary['cells']),
                       verified_process_files=sum(c['verified_process_files'] for c in summary['cells']))
    except BaseException as error:
        summary['error'] = repr(error)
        raise
    finally:
        summary['check_count'] = len(checks)
        args.output.write_text(json.dumps(summary,indent=2)+'\n')
        print(json.dumps({k:v for k,v in summary.items() if k not in ('cells','checks','limitations')}))


if __name__ == '__main__':
    main()
