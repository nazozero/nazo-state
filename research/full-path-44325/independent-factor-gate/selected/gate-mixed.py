"""End-to-end planned-arrival tails for the reduced PR, with duplicate main."""
import json, subprocess
from pathlib import Path
from factor import server, rotated, ticks

here=Path(__file__).resolve().parent
# Deliberately one CPU for the server, as in the previous mixed control.
import factor
factor.pin=lambda _: ['taskset','-c','0']
with (here/'mixed.jsonl').open('x',buffering=1) as out:
    for r in range(6):
        for period in (0,20_000_000):
            for arm in rotated(['main-a','recovery-trim','main-b'],r):
                with server(arm) as (p,port,_):
                    before=ticks(p.pid)
                    raw=subprocess.check_output([str(here/'mixed'),str(port),'100000','25000',str(period),'524288'],timeout=75)
                    cpu=ticks(p.pid)-before
                result=json.loads(raw)
                assert result['small']==100000 and result['cycles']==(125 if period else 0)
                print(json.dumps(dict(round=r,arm=arm,period=period,schedule_p999_ns=result['scheduled'][-1],
                    send_p999_ns=result['send'][-1],presend_p999_ns=result['presend'][-1],
                    server_cpu_ticks=cpu,**result)),file=out)
