#!/usr/bin/env python3
"""One existing H Memory replication contract, with explicit owned lifecycle evidence.

The product's replication_offsets.exercise and all fourteen H result assertions
are unchanged. Only the Memory selection runs, with RESP2 then RESP3 as in H.
The surrounding correctness runner owns this entire flat process group.
"""
import argparse
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import time
from types import SimpleNamespace

sys.dont_write_bytecode = True


def pin(path):
    with path.open('rb') as stream:
        return dict(bytes=path.stat().st_size,
                    sha256=hashlib.file_digest(stream, 'sha256').hexdigest())


def save(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True)+'\n')


def main():
    if not __debug__:
        raise SystemExit('Python -O is unsupported')
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', required=True, type=Path)
    parser.add_argument('--binary', required=True, type=Path)
    parser.add_argument('--binary-sha256', required=True)
    parser.add_argument('--output', required=True, type=Path)
    args=parser.parse_args()
    repo,binary,out=args.repo.resolve(),args.binary.resolve(),args.output.resolve()
    out.mkdir(parents=True,exist_ok=False)
    assert not out.is_relative_to(repo)
    before=pin(binary)
    assert before['sha256']==args.binary_sha256
    with binary.open('rb') as stream:
        assert stream.read(4)==b'\x7fELF'
    sys.path.insert(0,str(repo/'tools/redis_compat'))
    import matrix
    import replication_offsets as offsets
    import streams
    import wire
    original_connection=offsets.Connection
    original_replica=offsets.Replica
    connections=[]
    replicas=[]
    processes=[]
    rows=[]
    events=out/'stages.jsonl'
    record=dict(schema='pr158-ts-r6-active-wire-memory-v1',complete=False,
        product_contract_passed=False,performance=False,checks=0,error=None,
        binary_before=before,process_group=os.getpgrp(),server_processes=[],
        connections=[],replica_sockets=[],protocols=[2,3],mode='memory',rows=rows,
        scope='Unchanged H fourteen-result exercise, Memory subset only. No claim of active replication Write/Sync or native TS query under active replication.')

    def checkpoint():
        save(out/'results.json',record)

    def emit(event,**details):
        with events.open('a') as stream:
            print(json.dumps(dict(event=event,monotonic_ns=time.monotonic_ns(),**details)),file=stream,flush=True)
        checkpoint()

    class CapturedStdout:
        def __init__(self, raw, owner, item):
            self.raw,self.owner,self.item=raw,owner,item
            self.path=out/'server.stdout.log'
            self.path.write_bytes(b'')
        def readline(self,*a,**kw):
            value=self.raw.readline(*a,**kw)
            with self.path.open('ab') as stream:stream.write(value)
            return value
        def close(self):
            assert self.owner.returncode is not None, 'stdout close before server wait'
            tail=self.raw.read()
            with self.path.open('ab') as stream:stream.write(tail)
            self.item['stdout_eof_after_wait']=self.raw.read(1)==b''
            self.raw.close()
            self.item['stdout_closed']=self.raw.closed
            self.item['stdout']=pin(self.path)
            checkpoint()

    class ObservedProcess(subprocess.Popen):
        def __init__(self,command,*a,**kw):
            assert [str(x) for x in command]==[str(binary),'127.0.0.1:0','32']
            assert not kw.get('start_new_session') and kw.get('process_group') is None
            super().__init__(command,*a,**kw)
            item=dict(command=[str(x) for x in command],pid=self.pid,
                parent_pid=os.getpid(),owned_group=os.getpgid(self.pid),signals=[],waited=False,
                stdout_eof_after_wait=False,stdout_closed=False,returncode=None)
            self.receipt=item
            processes.append(self)
            record['server_processes'].append(item)
            assert item['owned_group']==record['process_group'], 'nested server process group'
            self.stdout=CapturedStdout(self.stdout,self,item)
            checkpoint()
        def terminate(self):
            self.receipt['alive_before_stop']=self.poll() is None
            self.receipt['signals'].append('SIGTERM');checkpoint()
            return super().terminate()
        def kill(self):
            self.receipt['signals'].append('SIGKILL');checkpoint()
            return super().kill()
        def wait(self,*a,**kw):
            value=super().wait(*a,**kw)
            self.receipt.update(waited=True,returncode=value)
            checkpoint()
            return value

    class TrackedConnection(original_connection):
        def __init__(self,*a,**kw):
            self.receipt=dict(index=len(connections),constructed=False,close_calls=0,
                              socket_closed=False,reader_closed=False)
            connections.append(self);record['connections'].append(self.receipt)
            super().__init__(*a,**kw)
            self.receipt.update(constructed=True,protocol=a[1] if len(a)>1 else kw.get('protocol',2),
                                fd=self.sock.fileno(),peer=list(self.sock.getpeername()))
            checkpoint()
        def close(self):
            self.receipt['close_calls']+=1
            reader=getattr(self,'reader',None)
            while reader is not None and hasattr(reader,'reader'):
                reader=reader.reader
            try:
                super().close()
            finally:
                self.receipt['socket_closed']=getattr(self,'sock',None) is not None and self.sock.fileno()==-1
                self.receipt['reader_closed']=reader is not None and reader.closed
                checkpoint()

    class TrackedReplica(original_replica):
        def __init__(self,*a,**kw):
            super().__init__(*a,**kw)
            self.receipt=dict(index=len(replicas),connection_index=self.connection.receipt['index'],
                handshake_complete=True,initial_offset=self.offset,closed=False)
            replicas.append(self);record['replica_sockets'].append(self.receipt)
            checkpoint()
        def close(self):
            try:
                super().close()
            finally:
                self.receipt.update(closed=self.connection.receipt['socket_closed'] and self.connection.receipt['reader_closed'],
                    final_offset=self.offset,stream_count=self.connection.reader.count,frames=self.frames)
                checkpoint()

    # Observe the original launcher without changing its command, readiness,
    # SIGTERM/fallback/wait behavior. Capture stdout at its existing close call.
    matrix.subprocess=SimpleNamespace(Popen=ObservedProcess,PIPE=subprocess.PIPE,TimeoutExpired=subprocess.TimeoutExpired)
    offsets.Connection=TrackedConnection
    offsets.Replica=TrackedReplica
    state=out/'server-state';state.mkdir()
    checkpoint()
    try:
        with streams.server(binary,state,None) as port:
            assert len(processes)==1 and processes[0].poll() is None
            record['port']=port
            for version in (2,3):
                item=dict(protocol=version,complete=False,checks=0)
                rows.append(item);checkpoint()
                with wire.recording() as observations:
                    try:
                        checks,frames=offsets.exercise(port,version,
                            stage=lambda name:emit('exercise-stage',protocol=version,stage=name))
                        values=[value for _,value in checks]
                        # Exact H effect_wire.py predicates, unchanged.
                        assert len(values)==14
                        assert all(x==[':','1'] for x in values[:5])
                        assert all(x==[':','0'] for x in values[5:7])
                        assert all(x is True for x in values[7:13])
                        assert values[-1]==[':','1']
                        item.update(complete=True,checks=14,results=checks,frames=frames)
                        record['checks']+=14
                    finally:
                        save(out/f'wire-resp{version}.json',observations)
                        item['wire_observations']=pin(out/f'wire-resp{version}.json')
                        checkpoint()
            assert len(connections)==10 and len(replicas)==2
            assert all(c.receipt['constructed'] and c.receipt['socket_closed'] and c.receipt['reader_closed']
                       for c in connections), 'exercise leaked an owned client socket'
            assert all(r.receipt['closed'] for r in replicas), 'replica socket still live'
            assert processes[0].poll() is None
        assert len(processes)==1
        receipt=processes[0].receipt
        assert receipt['waited'] and receipt['alive_before_stop'] and receipt['signals']==['SIGTERM']
        assert receipt['returncode'] in (0,-signal.SIGTERM)
        assert receipt['stdout_eof_after_wait'] and receipt['stdout_closed']
        assert not Path(f'/proc/{processes[0].pid}').exists(), 'waited PID is still present or reused'
        record['server_stderr']=pin(state/'server.log')
        record['binary_after']=pin(binary)
        assert record['binary_after']==before
        assert record['checks']==28 and len(rows)==2 and all(row['complete'] for row in rows)
        record.update(complete=True,product_contract_passed=True)
    except BaseException as error:
        record['error']=dict(type=type(error).__name__,message=str(error))
        raise
    finally:
        # The unchanged exercise ExitStack closes successful constructions. On
        # failure, finish any sockets constructed before that stack acquired it.
        for connection in connections:
            if not connection.receipt['socket_closed']:
                try:connection.close()
                except BaseException as error:
                    connection.receipt['cleanup_error']=repr(error)
        checkpoint()
    print(json.dumps(dict(complete=record['complete'],checks=record['checks'],
                          mode='memory',protocols=[2,3],performance=False)),flush=True)


if __name__=='__main__':
    main()
