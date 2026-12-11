#!/usr/bin/env python3
"""Serial no-Lua lifecycle and two-connection interference observations."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import random
import resource
import socket
import subprocess
import time

from lua_completion_ci import load_protocol, require
from lua_evalsha_ci import read_ready_line
from lua_evalsha_gate import response
from lua_research import host_counters, digest


def write(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def encode(args):
    result = b'*' + str(len(args)).encode() + b'\r\n'
    for arg in args:
        result += b'$' + str(len(arg)).encode() + b'\r\n' + arg + b'\r\n'
    return result


def one(port, args):
    with socket.create_connection(('127.0.0.1', port), timeout=10) as stream:
        stream.sendall(encode(args))
        received = bytearray()
        while True:
            part = stream.recv(65536)
            require(part, 'EOF before public reply')
            received.extend(part)
            require(len(received) <= 16*1024*1024, 'response exceeded observation limit')
            try:
                return response(bytes(received)), bytes(received)
            except ValueError as error:
                if not any(word in str(error) for word in ('truncated', 'partial')):
                    raise


def child_cpu():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return {'user_seconds': usage.ru_utime, 'system_seconds': usage.ru_stime}


@contextmanager
def owned_server(binary, data, folder, mode, cpus):
    folder.mkdir(parents=True, exist_ok=False)
    cmd = ['taskset', '-c', cpus, binary, '127.0.0.1:0', '32']
    if mode != 'memory': cmd += [str(data), mode]
    record = {'command': cmd, 'mode': mode, 'status': 'starting', 'normal_shutdown': False,
        'child_cpu_before': child_cpu(), 'child_cpu_scope': 'all direct children spawned within this server lifetime, including driver when present'}
    process = None
    with (folder / 'server.stderr').open('wb') as errors:
        try:
            record['before_spawn_ns'] = time.monotonic_ns()
            process = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=errors, cwd=folder)
            record['after_spawn_ns'] = time.monotonic_ns(); record['pid'] = process.pid
            first = read_ready_line(process.stdout, folder, record)
            port = int(first.decode().strip().rsplit(' ', 1)[-1].rsplit(':', 1)[1])
            pong, raw = one(port, [b'PING'])
            require(pong == ('simple', b'PONG'), 'startup public PING failed')
            record.update(status='ready', port=port, ping_reply_hex=raw.hex(), ready_ns=time.monotonic_ns(),
                smaps_after_ready=Path(f'/proc/{process.pid}/smaps_rollup').read_text(),
                status_after_ready=Path(f'/proc/{process.pid}/status').read_text())
            record['spawn_to_public_ready_ns'] = record['ready_ns'] - record['before_spawn_ns']
            yield process, port, record
        except BaseException as error:
            record.update(status='failed', error=repr(error)); raise
        finally:
            if process is not None:
                early = process.poll(); record['exit_before_shutdown'] = early
                record['before_shutdown_ns'] = time.monotonic_ns()
                if early is None:
                    try:
                        require('port' in record, 'no owned endpoint for shutdown')
                        shutdown_wire = encode([b'SHUTDOWN', b'NOW'])
                        record['shutdown_request_hex'] = shutdown_wire.hex()
                        reply = bytearray()
                        with socket.create_connection(('127.0.0.1', record['port']), timeout=10) as stream:
                            stream.sendall(shutdown_wire)
                            while part := stream.recv(65536):
                                reply.extend(part)
                                require(len(reply) <= 65536, 'unexpected shutdown output')
                        record['shutdown_reply_hex'] = reply.hex(); record['shutdown_eof'] = True
                    except BaseException as error:
                        record['shutdown_error'] = repr(error); process.terminate()
                try:
                    record['exit_code'] = process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    record['forced_kill'] = True; process.kill(); record['exit_code'] = process.wait(timeout=10)
                record['closed_ns'] = time.monotonic_ns()
                record['shutdown_ns'] = record['closed_ns'] - record['before_shutdown_ns']
                record['normal_shutdown'] = early is None and record['exit_code'] == 0 and record.get('shutdown_eof') is True and record.get('shutdown_reply_hex') == '' and 'shutdown_error' not in record
                if process.stdout is not None:
                    with (folder / 'server.stdout').open('ab') as stream: stream.write(process.stdout.read())
                    process.stdout.close()
            record['child_cpu_after'] = child_cpu()
            if record['normal_shutdown'] and record['status'] == 'ready': record['status'] = 'closed'
            write(folder / 'server.json', record)
    require(record['normal_shutdown'], 'owned server did not close normally; raw evidence retained')


def execute(command, folder, timeout=600):
    folder.mkdir(parents=True, exist_ok=True)
    entry = {'command': command, 'started_ns': time.monotonic_ns()}
    try:
        with (folder / 'driver.stdout').open('wb') as out, (folder / 'driver.stderr').open('wb') as err:
            result = subprocess.run(command, stdout=out, stderr=err, timeout=timeout)
        entry['exit_code'] = result.returncode
        require(result.returncode == 0, 'driver failed; full output retained')
        body = json.loads((folder / 'driver.stdout').read_text())
        require(body.get('status') == 'ok', 'driver incomplete')
        return body
    except BaseException as error:
        entry['error'] = repr(error); raise
    finally:
        entry['finished_ns'] = time.monotonic_ns(); write(folder / 'command.json', entry)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ('protocol', 'output', 'data-root', 'parent-identity', 'peer-identity'):
        parser.add_argument('--' + key, type=Path, required=True)
    parser.add_argument('--server-cpus', required=True); parser.add_argument('--driver-cpus', required=True)
    parser.add_argument('--comparison', choices=('AA', 'AB'), required=True)
    args = parser.parse_args(); p = load_protocol(args.protocol)
    require(not args.output.exists() and not args.data_root.exists(), 'output/data exists; never overwrite')
    args.output.mkdir(parents=True); args.data_root.mkdir(parents=True)
    identities = {name: json.loads(path.read_text()) for name, path in [('parent',args.parent_identity), ('peer',args.peer_identity)]}
    for name, identity in identities.items():
        wanted = p['parent_commit'] if name == 'parent' or args.comparison == 'AA' else p['candidate_commit']
        require(identity['commit'] == wanted, 'role commit differs')
        for item in identity['executables'].values(): require(digest(item['path']) == item['sha256'], 'frozen ELF differs')
    write(args.output / 'metadata.json', {'schema':'pr158.completion-extra.v1','protocol':p,'comparison':args.comparison,
        'identities':identities,'arguments':{k:str(v) if isinstance(v,Path) else v for k,v in vars(args).items()},
        'host_before':host_counters()})
    # 2 paths * 3 modes * 6 paired observations * 2 roles, never startup P99.
    startup_plan = []
    for index,(path,mode) in enumerate((path,mode) for path in p['startup']['paths'] for mode in p['modes']):
        for block in range(p['startup']['pairs']):
            roles = ['parent','peer'] if (index+block)%2 == 0 else ['peer','parent']
            startup_plan.extend({'path':path,'mode':mode,'block':block,'role':role} for role in roles)
    write(args.output / 'startup-plan.json', startup_plan)
    with (args.output / 'startup.jsonl').open('w') as rows:
        for index,cell in enumerate(startup_plan):
            folder=args.output/f'startup-{index:04d}'; data=args.data_root/f'startup-{index:04d}'
            role=identities[cell['role']]['executables']; before=host_counters()
            if cell['path']=='embedded':
                data.mkdir()
                result=execute(['taskset','-c',args.server_cpus,role['startup']['path'],cell['mode'],str(data)],folder)
                require(result.get('lua_used') is False and result.get('ping_verified') is True and result.get('mode')==cell['mode'], 'embedded startup contract differs')
            else:
                with owned_server(role['server']['path'],data,folder/'server',cell['mode'],args.server_cpus) as (_,_,record):
                    pass
                result=record
            rows.write(json.dumps({'cell':index,**cell,'result':result,'host_before':before,'host_after':host_counters()})+'\n');rows.flush()
    cases=[(mode,resp) for mode in p['modes'] for resp in p['concurrent']['protocols']]
    rng=random.Random(p['seed']); plan=[]
    for block in range(p['blocks_per_panel']):
        shuffled=cases.copy();rng.shuffle(shuffled)
        for mode,resp in shuffled:
            roles=['parent','peer'] if (block+cases.index((mode,resp)))%2==0 else ['peer','parent']
            plan.extend({'mode':mode,'protocol':resp,'block':block,'role':role} for role in roles)
    write(args.output/'concurrent-plan.json',plan)
    with (args.output/'concurrent.jsonl').open('w') as rows:
        for index,cell in enumerate(plan):
            folder=args.output/f'concurrent-{index:04d}';data=args.data_root/f'concurrent-{index:04d}';role=identities[cell['role']]['executables']
            before=host_counters()
            with owned_server(role['server']['path'],data,folder/'server',cell['mode'],args.server_cpus) as (process,port,server):
                command=['taskset','-c',args.driver_cpus,role['driver']['path'],'--path','tcp','--mode',cell['mode'],
                    '--workload','get_with_lua','--resp',cell['protocol'][-1],'--addr',f'127.0.0.1:{port}','--pid',str(process.pid),
                    '--seconds',str(p['seconds_per_cell']),'--min-samples',str(p['min_samples_per_cell']),
                    '--warmup-samples',str(p['warmup_samples']),'--label',cell['role']]
                result=execute(command,folder)
            reopen=None
            if cell['mode']!='memory':
                with owned_server(role['server']['path'],data,folder/'reopen',cell['mode'],args.server_cpus) as (_,port,reopened):
                    key=b'pr158:d:lua_path_bench:counter'
                    observed,raw=one(port,[b'GET',key+b':lua'])
                    require(observed==str(result['lua_final_value']).encode(),'acknowledged Lua writes did not survive normal reopen')
                    ordinary,ordinary_raw=one(port,[b'GET',key])
                    require(ordinary==p['concurrent']['ordinary_value'].encode(),'ordinary value differs after reopen')
                    reopen={'lua_reply_hex':raw.hex(),'ordinary_reply_hex':ordinary_raw.hex(),'verified':True}
                reopen['server']=reopened
            rows.write(json.dumps({'cell':index,**cell,'result':result,'server':server,'reopen':reopen,
                'host_before':before,'host_after':host_counters()})+'\n');rows.flush()
            print(json.dumps({'phase':'concurrent','cell':index,**cell,'ordinary_samples':result['ordinary']['samples'],'lua_samples':result['lua']['samples']}),flush=True)
    write(args.output/'complete.json',{'status':'complete','startup_cells':len(startup_plan),'concurrent_cells':len(plan),'host_after':host_counters()})
    return 0

if __name__=='__main__':
    raise SystemExit(main())
