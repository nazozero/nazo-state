#!/usr/bin/env python3
"""Absolute medians, minimum and maximum across independent scored processes."""
import collections
import json
import statistics
import sys
from pathlib import Path

def metrics(m,timed):
    if timed:
        return {k[:-3]+"_us":v/1e3 for k,v in m.items() if k.endswith("_ns") and k.startswith(("snapshot_","e2e_","outside_","accepted_","scheduled_","admission_lag_"))} | {k:v for k,v in m.items() if k in ('e2e_n','outside_n','snapshot_n','accepted_n')}
    n=m['operations']
    return {
        'ops_s':n*1e9/m['submit_ns'], 'drained_ops_s':n*1e9/m['through_drain_ns'],
        'sync_ops_s':n*1e9/m['through_sync_ns'],'explicit_sync_ms':m['explicit_sync_ns']/1e6,'through_sync_cpu_ns_op':m['through_sync_cpu_ns']/n,'through_sync_kernel_mib':m['through_sync_kernel_bytes']/2**20,
        'through_close_ops_s':n*1e9/m['through_close_ns'],'through_close_cpu_ns_op':m['through_close_cpu_ns']/n, 'through_close_kernel_mib':m['through_close_kernel_bytes']/2**20, 'close_ms':m['close_ns']/1e6,
        'cpu_ns_op':m['cpu_ns']/n, 'drain_ms':m['drain_ns']/1e6, 'reopen_ms':m['reopen_ns']/1e6,
        'rss_mib':m['rss_kib']/1024, 'kernel_write_mib':m['kernel_write_bytes']/2**20,
        'syscall_write_mib':m['wchar']/2**20, 'full_returns':m['completed_full_retries'],
        'retry_pct':100*m['logical_writes_retried']/n,'final_mib':m['final_bytes']/2**20,
        'writer_wchar':m['writer_wchar'],'writer_syscw':m['writer_syscw'],
        'snapshots':m['snapshots'], 'before_drain_snapshots':m['snapshots_through_submit'],
        'max_shard_peak_pending':m['max_shard_peak_pending'],
        'max_shard_peak_pending_mib':m['max_shard_peak_pending_bytes']/2**20,
        'wal_records':m['wal_records'],'wal_syncs':m['wal_syncs'],
    }

def main():
    rows=[json.loads(s) for s in Path(sys.argv[1]).read_text().splitlines()]
    assert all(r['status']==0 for r in rows)
    assert len({(r['round'],r['profile'],r['arm'],r['timed']) for r in rows})==len(rows)
    if '--paired' in sys.argv[2:]:
        print('profile\tcomparison\tquantity\tn\tmedian_ratio\tmin\tmax\tcandidate_lower\tcandidate_higher')
        for profile in ('hot','rotate','sparse','pressure','paced'):
            pairs=[('default','write'),('rotate','default'),('disabled','memory'),('snapshot','disabled')]
            if profile=='pressure': pairs=[('pressure','rotate'),('shared','pressure')]
            if profile=='paced': pairs=[('rotate','default'),('default','disabled'),('disabled','memory')]
            for test,control in pairs:
                measures=collections.defaultdict(list)
                for rnd in sorted({r['round'] for r in rows}):
                    for timing in ('yes','no'):
                        matches={r['arm']:r for r in rows if r['round']==rnd and r['profile']==profile and r['timed']==timing}
                        if test not in matches or control not in matches: continue
                        t,c=(metrics(matches[a]['metrics'],timing=='yes') for a in (test,control))
                        for k in sorted(t.keys() & c.keys()):
                            if c[k] and not k.endswith('_n'): measures[k].append(t[k]/c[k])
                for k,v in sorted(measures.items()):
                    print(profile, test+'/'+control, k,len(v), *(f'{x:.6f}' for x in [statistics.median(v),min(v),max(v)]),
                          sum(x<1 for x in v),sum(x>1 for x in v),sep='\t')
        return
    by=collections.defaultdict(list)
    for r in rows:
        for k,v in metrics(r['metrics'],r['timed']=='yes').items():
            by[r['profile'],r['arm'],k].append(v)
    print('profile\tarm\tquantity\tn\tmedian\tmin\tmax')
    for key,vals in sorted(by.items()):
        print(*key,len(vals),*(f'{x:.6f}' for x in [statistics.median(vals),min(vals),max(vals)]),sep='\t')
if __name__=='__main__':main()
