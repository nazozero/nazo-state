#!/usr/bin/env python3
"""Observe full -> no-Lua -> full native function recovery and explicit RDB rejection.

This is a correctness oracle, not a performance benchmark. Both Write and Sync
retain the exact opaque function row through native checkpoint. The reduced
server must fail unsupported import, SAVE and full-resync before publishing
replacement data or success. Requests, replies, logs and executable hashes are
retained. The raw observer links to each build's actual public NativeStore.
"""
import argparse
from contextlib import closing
import hashlib
import json
from pathlib import Path
import subprocess

from matrix import running
from wire import Connection, recording


def sha256(path):
    with path.open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def require(actual, expected, context):
    if actual != expected:
        raise AssertionError((context, 'expected', expected, 'actual', actual))
    return actual


def rejected(reply, context, text='lua capability'):
    if reply[0] != '-' or text is not None and text not in reply[1]:
        raise AssertionError((context, 'expected error containing', text, reply))
    return reply


def bulk(reply):
    if reply[0] != '$' or reply[1] is None:
        raise AssertionError(('expected bulk', reply))
    return bytes.fromhex(reply[1])


def command(binary, native, mode, snapshots):
    args = [str(binary), '127.0.0.1:0', '8']
    if native is not None:
        args += [str(native), mode]
    return args + ['--dir', str(snapshots), '--dbfilename', 'functions.rdb']


def observe(probe, native, directory, label):
    args = [str(probe), str(native)]
    run = subprocess.run(args, capture_output=True, timeout=10)
    (directory / f'{label}.stdout.json').write_bytes(run.stdout)
    (directory / f'{label}.stderr.log').write_bytes(run.stderr)
    (directory / f'{label}.command.json').write_text(json.dumps({
        'command': args, 'exit_code': run.returncode,
    }, indent=2) + '\n')
    require(run.returncode, 0, 'public native observer succeeds')
    value = json.loads(run.stdout)
    require(value['key_hex'], 'ff464e', 'physical function catalog identity')
    require(value['expires_unix_ms'], None, 'catalog has no deadline')
    require(value['no_evict'], False, 'catalog access metadata')
    if not value['value_hex']:
        raise AssertionError('empty function row')
    return value


def failed_memory_import(binary, snapshots, directory):
    directory.mkdir()
    args = command(binary, None, None, snapshots)
    process = subprocess.Popen(args, cwd=directory, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        stdout, stderr = process.communicate(timeout=10)
    except subprocess.TimeoutExpired:
        process.kill()
        stdout, stderr = process.communicate()
        (directory / 'stdout.bin').write_bytes(stdout)
        (directory / 'server.log').write_bytes(stderr)
        raise AssertionError('reduced startup did not reject function RDB')
    (directory / 'stdout.bin').write_bytes(stdout)
    (directory / 'server.log').write_bytes(stderr)
    if process.returncode == 0 or stdout or b'lua capability' not in stderr:
        raise AssertionError(('unsupported import must fail before readiness', process.returncode,
                              stdout, stderr))
    return {'command': args, 'exit_code': process.returncode,
            'stdout_hex': stdout.hex(), 'stderr_hex': stderr.hex()}


def exercise(full, reduced, full_probe, reduced_probe, directory, mode, protocol, result):
    native = directory / 'native'
    snapshots = directory / 'snapshots'
    snapshots.mkdir()
    rdb = snapshots / 'functions.rdb'
    source = b"#!lua name=roundtrip\nredis.register_function('roundtrip',function(keys,args) return redis.call('GET',keys[1]) end)"
    value = b'\0function-value\xff'
    result.update(mode=mode, protocol=protocol, stages=[])

    def stage(label, binary):
        path = directory / label
        path.mkdir()
        args = command(binary, native, mode, snapshots)
        result['stages'].append({'name': label, 'command': args})
        return running(args, path)

    def check_function(conn, expected):
        require(conn.request('FCALL', 'roundtrip', 1, 'ordinary'), ['$', expected.hex()],
                'function uses the shared native ordinary value')
        require(conn.request('GET', b'\xffFN'), ['$', b'logical-shadow'.hex()],
                'logical key does not alias the reserved native catalog')

    with stage('full-before', full) as port, closing(Connection(port, protocol)) as conn:
        require(conn.request('SET', 'ordinary', value), ['+', 'OK'], 'ordinary binary value')
        require(conn.request('SET', b'\xffFN', b'logical-shadow'), ['+', 'OK'], 'logical shadow')
        require(conn.request('FUNCTION', 'LOAD', source), ['$', b'roundtrip'.hex()], 'load function')
        check_function(conn, value)
        result['function_dump'] = conn.request('FUNCTION', 'DUMP')
        require(conn.request('SAVE'), ['+', 'OK'], 'full snapshot succeeds')
        require(conn.request('NZSYNC'), ['+', 'OK'], 'native persistence barrier')
    original = observe(full_probe, native, directory, 'full-before-native')
    result['native_before'] = original
    original_rdb = sha256(rdb)
    result['original_rdb_sha256'] = original_rdb

    memory = directory / 'full-memory-import'
    memory.mkdir()
    args = command(full, None, None, snapshots)
    with running(args, memory) as port, closing(Connection(port, protocol)) as conn:
        check_function(conn, value)
        require(conn.request('FUNCTION', 'DUMP'), result['function_dump'], 'valid RDB preserves library')
    require(sha256(rdb), original_rdb, 'valid import leaves RDB unchanged')
    result['rejected_memory_import'] = failed_memory_import(
        reduced, snapshots, directory / 'no-lua-memory-import')
    require(sha256(rdb), original_rdb, 'rejected import leaves RDB unchanged')
    result['native_reduced_open'] = observe(reduced_probe, native, directory, 'reduced-open-native')
    require(result['native_reduced_open'], original, 'reduced native recovery retains exact catalog bytes')

    updated = b'\xffchanged-through-reduced\0'
    with stage('no-lua-native', reduced) as port, closing(Connection(port, protocol)) as conn:
        require(conn.request('GET', 'ordinary'), ['$', value.hex()], 'ordinary native recovery')
        require(conn.request('GET', b'\xffFN'), ['$', b'logical-shadow'.hex()], 'logical shadow recovery')
        rejected(conn.request('FUNCTION', 'LIST'), 'function route omitted', 'unknown command')
        rejected(conn.request('EVAL', 'return 1', 0), 'eval route omitted', 'unknown command')
        require(conn.request('SET', 'ordinary', updated), ['+', 'OK'], 'ordinary mutation still works')
        rejected(conn.request('SAVE'), 'unsupported SAVE must not acknowledge success')
        require(sha256(rdb), original_rdb, 'failed SAVE keeps previous RDB')
        for attach in (('PSYNC', '?', -1), ('SYNC',)):
            with closing(Connection(port)) as replica:
                rejected(replica.request(*attach), 'failed full snapshot is first response')
                require(replica.request('PING'), ['+', 'PONG'], 'failed attach retains ordinary client')
            if b'connected_slaves:0\r\n' not in bulk(conn.request('INFO', 'REPLICATION')):
                raise AssertionError('failed full snapshot registered a replica')
        require(conn.request('NZCHECKPOINT'), ['+', 'OK'], 'native checkpoint retains opaque row')
        require(conn.request('NZSYNC'), ['+', 'OK'], 'native checkpoint persistence barrier')
    require(sha256(rdb), original_rdb, 'reduced native stage preserves prior snapshot')
    result['native_reduced_checkpoint'] = observe(
        reduced_probe, native, directory, 'reduced-checkpoint-native')
    require(result['native_reduced_checkpoint'], original, 'reduced checkpoint preserves exact catalog bytes')

    with stage('full-after', full) as port, closing(Connection(port, protocol)) as conn:
        check_function(conn, updated)
        require(conn.request('FUNCTION', 'DUMP'), result['function_dump'], 'library behavior and image restored')
        require(conn.request('SAVE'), ['+', 'OK'], 'snapshot works after restoring Lua capability')
        require(conn.request('NZSYNC'), ['+', 'OK'], 'final native persistence barrier')
    result['native_after'] = observe(full_probe, native, directory, 'full-after-native')
    require(result['native_after'], original, 'full reopen retains exact catalog bytes')
    result['complete'] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('full', 'without-lua', 'full-native-probe', 'without-lua-native-probe', 'out'):
        parser.add_argument('--' + name, type=Path, required=True)
    args = parser.parse_args()
    full, reduced, output = args.full.resolve(), args.without_lua.resolve(), args.out.resolve()
    full_probe, reduced_probe = args.full_native_probe.resolve(), args.without_lua_native_probe.resolve()
    output.mkdir(parents=True, exist_ok=False)
    report = {'complete': False, 'script_sha256': sha256(Path(__file__)), 'cases': []}
    for key, path in [('full', full), ('without_lua', reduced), ('full_native_probe', full_probe),
                      ('without_lua_native_probe', reduced_probe)]:
        report[key] = {'path': str(path), 'sha256': sha256(path)}
    report['probe_source_sha256'] = sha256(Path(__file__).with_name('native_function_observe.rs'))
    try:
        with recording() as requests:
            report['observations'] = requests
            for mode in ('write', 'sync'):
                for protocol in (2, 3):
                    directory = output / f'{mode}-resp{protocol}'
                    directory.mkdir()
                    case = {'complete': False}
                    report['cases'].append(case)
                    exercise(full, reduced, full_probe, reduced_probe, directory, mode, protocol, case)
        report['complete'] = True
    except BaseException as error:
        report['failure'] = {'type': type(error).__name__, 'message': str(error)}
        raise
    finally:
        (output / 'report.json').write_text(json.dumps(report, indent=2) + '\n')


if __name__ == '__main__':
    main()
