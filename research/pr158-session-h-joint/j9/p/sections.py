"""Validate the reporting boundary before measurements. Real TCP, no instrumentation."""
import re,sys,json,subprocess as sp
from memory_wire import connect

def check(arm):
    with sp.Popen([arm+'/target-builtin/release/nazo-state-server','127.0.0.1:0','128'],stdout=sp.PIPE,text=True) as pr:
        try:
            addr=pr.stdout.readline().strip()
            with connect(addr) as q:
                def info(*args):
                    row=q('INFO',*args)
                    assert isinstance(row,bytes) and not row.startswith(b'-ERR'),row[:50]
                    return row
                def total(row):
                    return int(re.search(rb'\btotal_commands_processed:(\d+)',row)[1])
                def expect(row,track):
                    assert (b'# Latencystats\r\n' in row)==track
                    calls=[int(n) for n in re.findall(rb'cmdstat_[^:]+:calls=(\d+)',row)]
                    assert total(row)==sum(calls),(total(row),calls)
                history=[]
                for enabled in (True,False,True):
                    assert q('CONFIG','SET','latency-tracking','yes' if enabled else 'no')==b'+OK'
                    assert q('CONFIG','RESETSTAT')==b'+OK'
                    start=total(info('STATS'))
                    assert q('SET',b'b\x00',b'abc')==b'+OK'
                    assert q('GET',b'b\x00')==b'abc'
                    assert q('GET',b'ghost') is None
                    assert q('INCR',b'b\x00').startswith(b'-ERR')
                    assert q('GET').startswith(b'-ERR')
                    a=info('STATS')
                    assert b'cmdstat_get:' not in a
                    assert total(a)==start+5,(start,a)
                    b=info('STATS','COMMANDSTATS','LATENCYSTATS')
                    assert total(b)==total(a)+1
                    expect(b,enabled)
                    assert re.search(rb'cmdstat_get:calls=2,.*rejected_calls=1,failed_calls=0',b)
                    aggregate=info('LATENCYSTATS','STATS')
                    assert total(aggregate)==total(b)+1 and (b'# Latencystats\r\n' in aggregate)==enabled
                    assert b'cmdstat_get:' not in aggregate
                    assert b'total_commands_processed:' not in info('SERVER')
                    full=info('ALL')
                    expect(full,enabled)
                    assert total(full)==total(b)+3
                    history.append([enabled,start,total(a),total(b),total(aggregate),total(full)])
                print(json.dumps(dict(arm=arm,totals=history)),flush=True)
        finally:
            pr.terminate()
            pr.wait(6)
for arm in sys.argv[1:]:check(arm)
