#!/usr/bin/env python3
"""Sample the unchanged default ELF; these instrumented runs are not acceptance data."""
import hashlib
import json
import pathlib
import socket
import subprocess as sp
import sys
import time

P = pathlib.Path
product = P(sys.argv[1]).resolve()
output = product/'profile'
output.mkdir(exist_ok=False)
manifest = json.loads((product/'manifest.json').read_text())
assert manifest['complete']
digest = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
assert digest(product/'server') == manifest['binaries']['server']['sha256']
assert digest(product/'tcp-client') == manifest['binaries']['tcp-client']['sha256']
operations = sys.argv[2:] or ['get', 'set', 'mget', 'mix']
assert operations and set(operations) <= {'get', 'set', 'mget', 'mix'}
assert len(operations) == len(set(operations))
pipeline, connections, size = 16, 16, 64
# Final values in the retained client describe the complete 2560-command
# schedule. A partial schedule is valid traffic but has a different oracle.
count = 320 * (2560 // pipeline)
assert count % (2560 // pipeline) == 0
receipt = {'source': manifest['source'], 'server': manifest['binaries']['server'],
           'client': manifest['binaries']['tcp-client'], 'controller_sha256': digest(P(__file__)),
           'scope': 'Diagnostic sampling only; no instrumented QPS or latency is an acceptance result.',
           'event': 'cpu-clock', 'frequency': 199, 'server_cpus': [0, 1],
           'client_cpus': [2, 3], 'runs': []}
try:
    choices = sorted(P('/usr/lib/linux-tools').glob('*/perf'))
    assert choices, 'perf package did not provide an executable'
    perf = choices[-1]
    receipt['perf_version'] = sp.check_output([str(perf), '--version'], text=True).strip()
    for op in operations:
        server = client = None
        run = {'op': op, 'pipeline': pipeline, 'connections': connections,
               'size': size, 'batches': count, 'complete': False}
        receipt['runs'].append(run)
        command = ['sudo', str(perf), 'record', '-q', '-e', 'cpu-clock', '-F', '199', '--call-graph', 'dwarf,8192',
                   '-o', str(output/(op+'.data')), '--', 'taskset', '-c', '0,1',
                   str(product/'server'), '127.0.0.1:0', '128']
        started = time.monotonic()
        with (output/(op+'-perf.log')).open('w') as errors:
            try:
                server = sp.Popen(command, stdout=sp.PIPE, stderr=errors, text=True,
                                  start_new_session=True)
                address = server.stdout.readline().strip()
                assert address.startswith('127.0.0.1:'), address
                client = sp.Popen(['taskset', '-c', '2,3', str(product/'tcp-client'), address,
                                   op, str(pipeline), str(connections), str(count), str(size)], stdin=sp.PIPE,
                                  stdout=sp.PIPE, stderr=errors, text=True)
                assert client.stdout.readline().strip() == 'ready'
                client.stdin.write('go\n'); client.stdin.flush()
                elapsed = int(client.stdout.readline())
                checked = client.communicate('check\n', timeout=30)[0]
                run.update(client_exit=client.returncode, instrumented_elapsed_ns=elapsed,
                           checked_reply_quantiles=checked.strip())
                assert client.returncode == 0, (op, 'client validation', client.returncode)
                with socket.create_connection(('127.0.0.1', int(address.split(':')[1])), timeout=10) as control:
                    control.sendall(b'*2\r\n$8\r\nSHUTDOWN\r\n$6\r\nNOSAVE\r\n')
                    control.settimeout(10)
                    while control.recv(4096):
                        pass
                run['server_exit'] = server.wait(timeout=20)
                assert run['server_exit'] == 0, (op, 'server exit', run['server_exit'])
                run.update(command=command, wall_seconds=time.monotonic()-started)
                for name, children in [('self', '--no-children'), ('inclusive', '--children')]:
                    report = ['sudo', str(perf), 'report', '--stdio', children, '--percent-limit', '0.5',
                              '--sort', 'symbol', '--call-graph', 'none', '-i', str(output/(op+'.data'))]
                    with (output/(op+'-'+name+'.txt')).open('w') as text:
                        sp.run(report, stdout=text, stderr=errors, check=True)
                run['complete'] = True
            finally:
                if client is not None and client.poll() is None:
                    client.kill(); client.wait(timeout=5)
                if server is not None and server.poll() is None:
                    sp.run(['sudo', 'kill', '-TERM', '--', '-'+str(server.pid)], check=False)
                    server.wait(timeout=10)
    assert digest(product/'server') == manifest['binaries']['server']['sha256']
    assert digest(product/'tcp-client') == manifest['binaries']['tcp-client']['sha256']
    receipt['complete'] = True
except BaseException as error:
    receipt.update(complete=False, error=repr(error))
    raise
finally:
    (output/'receipt.json').write_text(json.dumps(receipt, indent=2, sort_keys=True)+'\n')
    # perf is privileged on the isolated runner; artifact upload is not.
    sp.run(['sudo', 'chmod', '-R', 'a+rX', str(output)], check=True)
