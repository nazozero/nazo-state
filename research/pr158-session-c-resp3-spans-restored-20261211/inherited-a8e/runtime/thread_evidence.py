"""Untimed Linux thread/affinity evidence for the explicitly requested topology."""
import os
from pathlib import Path
import time


def parse_stat(raw):
    # comm is parenthesized and can itself contain spaces or parentheses.
    # Fields after the final ')' start at proc stat field 3 (state).
    left=raw.find('(');right=raw.rfind(')')
    if left<=0 or right<=left:
        raise ValueError('invalid proc thread stat comm boundary')
    fields=raw[right+1:].split()
    if len(fields)<20:
        raise ValueError('truncated proc thread stat')
    return dict(tid=int(raw[:left].strip()),comm=raw[left+1:right],state=fields[0],
        utime_ticks=int(fields[11]),stime_ticks=int(fields[12]),starttime_ticks=int(fields[19]))


def expected_reactors(topology,effective_mode):
    if topology not in ('isolated','two-reactor-smt'):
        raise ValueError('unknown thread observation topology '+str(topology))
    # Write uses reactor::serve directly. Memory and Sync-group use admission.
    return 2 if topology=='two-reactor-smt' and effective_mode not in ('write','write-group') else 1


def validate(snapshot,topology,effective_mode,server_cpus):
    expected=expected_reactors(topology,effective_mode)
    errors=list(snapshot.get('read_errors',[]))
    threads=snapshot['threads']
    workers=[row for row in threads if row['comm'].startswith('nazo-io-')]
    names=sorted(row['comm'] for row in workers)
    wanted=['nazo-io-0','nazo-io-1'] if expected==2 else []
    if names!=wanted:
        errors.append('expected reactor names '+repr(wanted)+'; observed '+repr(names))
    if expected==2:
        affinities=[row['affinity'] for row in workers]
        if any(len(mask)!=1 or mask[0] not in server_cpus for mask in affinities):
            errors.append('each I/O reactor must be pinned to one declared server CPU')
        if sorted(mask[0] for mask in affinities if len(mask)==1)!=sorted(server_cpus):
            errors.append('two I/O reactors must occupy the two different declared server CPUs')
    main=[row for row in threads if row['tid']==snapshot['pid']]
    if len(main)!=1 or main[0]['affinity']!=sorted(server_cpus):
        errors.append('main service thread affinity differs from the declared server mask')
    return dict(expected_reactors=expected,observed_io_workers=workers,
        write_single_reactor_control=topology=='two-reactor-smt' and expected==1,
        valid=not errors,errors=errors)


def observe(pid,topology,effective_mode,server_cpus):
    started=time.monotonic_ns()
    threads=[];errors=[]
    for directory in sorted(Path(f'/proc/{pid}/task').iterdir(),key=lambda path:int(path.name)):
        tid=int(directory.name)
        try:
            comm=(directory/'comm').read_text().strip()
            affinity=sorted(os.sched_getaffinity(tid))
            stat_raw=(directory/'stat').read_text()
            stat=parse_stat(stat_raw)
            if stat['tid']!=tid:
                raise ValueError('proc thread stat TID differs from directory')
        except (OSError,ValueError) as error:
            errors.append(f'TID {tid} unavailable during observation: {error}')
            continue
        threads.append(dict(tid=tid,comm=comm,affinity=affinity,stat_raw=stat_raw,stat=stat))
    snapshot=dict(pid=pid,started_monotonic_ns=started,finished_monotonic_ns=time.monotonic_ns(),
        threads=threads,read_errors=errors,topology=topology,effective_mode=effective_mode,
        server_cpus=sorted(server_cpus),clock_ticks_per_second=os.sysconf('SC_CLK_TCK'))
    snapshot['validation']=validate(snapshot,topology,effective_mode,server_cpus)
    return snapshot


def require_valid(snapshot):
    if not snapshot['validation']['valid']:
        raise RuntimeError('observed service topology failed: '+'; '.join(snapshot['validation']['errors']))


def require_stable(before,after):
    require_valid(before);require_valid(after)
    # Cumulative CPU counters naturally advance during valid work. Keep the
    # original stability contract on TID/name/affinity only; CPU activity is
    # descriptive evidence, with no nonzero requirement (including smokes).
    def identity(row):
        return dict(tid=row['tid'],comm=row['comm'],affinity=row['affinity'])
    first=[identity(row) for row in before['validation']['observed_io_workers']]
    last=[identity(row) for row in after['validation']['observed_io_workers']]
    if first!=last:
        raise RuntimeError('I/O reactor TIDs/names/affinity changed across the measurement')
