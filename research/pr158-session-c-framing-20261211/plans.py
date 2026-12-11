"""Frozen framing-only source identities and declared full-feature TCP geometry."""
import os
from pathlib import Path

BASE = '3207c15d75d926846fde6d3e368d4de81a4dca3d'
REFS = {
    'baseline': dict(commit=BASE, tree='c91a238e945668baa3a291efc6ee47609bcacc4b', chain=[]),
    'framing': dict(commit='63b30d939eba0785aacdc25cd98dbc58a2dced35',
        tree='62fd3e91b93d263c03bdb7a80892e618d9a52e2c',
        chain=['c9b32086124474ee09d6bef354cb697ca807c9c9','63b30d939eba0785aacdc25cd98dbc58a2dced35'],
        changed_paths=['crates/nazo-state-server/src/lib.rs','docs/convergence/source-manifest.json']),
}
AA_FIRST = ['A','B','B','A','A','B']
AB_FIRST = ['A','B','B','A','A','B']
AA_BOUNDS = {'commands_per_second':[.95,1.05], 'cpu_ns':[.95,1.05], 'p99_us':[.85,1.15],
             'client_cpu_ns_per_command':[.95,1.05], 'total_cpu_ns_per_command':[.95,1.05]}
METRICS = (*AA_BOUNDS, 'rss_kib','pss_kib','client_rss_kib','client_pss_kib','total_rss_kib','total_pss_kib')
TIMED_MS = 3000
LOOP_BUDGET_MS = 12000
MAX_WAL_MIB = 512
MAX_MGET_WIDTH = 512
MAX_DISTINCT_READ_KEYS = 64


def cell(label, workload='get', surface='tcp', pipeline=1, protocol=2, mode='memory',
         tracking='disabled', value_bytes=32, keys=64, mget_keys=1, purpose='representative'):
    return dict(label=label,workload=workload,surface=surface,pipeline=pipeline,resp_version=protocol,
        mode=mode,tracking_state=tracking,value_bytes=value_bytes,keys=keys,mget_keys=mget_keys,purpose=purpose)


def array_wire_bytes(width,value):
    return len(str(width))+3 + width*(value+len(str(value))+5)


def value_at_wire_boundary(width,boundary):
    value=max(1,boundary//width-32)
    while array_wire_bytes(width,value)<boundary:
        value+=1
    return value


def mget(label,width,value,protocol=2,pipeline=1,surface='tcp',mode='memory',purpose='framing directory'):
    case=cell(label,workload='mget',surface=surface,pipeline=pipeline,protocol=protocol,mode=mode,
        value_bytes=value,keys=64,mget_keys=width,purpose=purpose)
    case.update(reply_wire_bytes=array_wire_bytes(width,value),distinct_keys_per_command=min(width,64),
        repeated_key_geometry=width>64,ordered_positions_per_reply=width,
        direct_array_geometry=('excluded_by_durability' if mode!='memory' else
            'below_size_threshold' if array_wire_bytes(width,value)<32768 else
            'size_eligible_requires_runtime_trailing_and_empty_output'),
        eligibility_scope='pipeline length does not determine branch entry; receive segmentation and reactor-turn boundaries may permit P16 direct sends; no branch-hit or syscall-count claim',
        parent_dense_iovecs=3*width+1,candidate_dense_iovecs=2*width+2)
    return case


def blueprint(study):
    if study!='framing':raise ValueError('only the independent framing study is declared')
    cases=[]
    for width in (1,4,8,16):
        cases.append(mget(f'mget-n{width}-wire32768-resp2',width,value_at_wire_boundary(width,32768),
            purpose='n1 no-directory-count-gain control' if width==1 else 'narrow framing path'))
    for width in (340,341,342,511,512):
        cases.append(mget(f'mget-n{width}-value128-resp2',width,128,
            purpose='1024-iovec boundary; repeated 64 physical keys with ordered position checks'))
    cases.append(mget('mget-n8-wire65536-resp3',8,value_at_wire_boundary(8,65536),protocol=3,purpose='RESP3 larger reply control'))
    cases.append(mget('mget-n512-value128-resp3',512,128,protocol=3,purpose='RESP3 repeated-key iovec boundary'))
    cases.append(mget('mget-n8-p16-wire32768',8,value_at_wire_boundary(8,32768),pipeline=16,purpose='pipeline-buffer control; direct entry depends on receive and turn boundaries'))
    for width in (8,16):
        cases.append(mget(f'tcp4-mget-n{width}-wire32768',width,value_at_wire_boundary(width,32768),surface='tcp4',
            purpose='four clients share one client CPU; single-reactor load control'))
    cases.append(mget('mget-n8-below-entry-32764',8,4086,purpose='below-32KiB direct-array entry control'))
    cases.extend([
        cell('get-p1-resp2',purpose='ordinary scalar control'),
        cell('get-p16-resp2',pipeline=16,purpose='ordinary pipelined scalar control'),
        cell('set-p16-resp2',workload='set',pipeline=16,purpose='ordinary Memory write control'),
        cell('mixed50-p16-resp3',workload='mixed50',pipeline=16,protocol=3,purpose='ordinary Memory mixed control'),
    ])
    for mode in ('write','sync'):
        cases.append(mget(f'{mode}-mget-n8-wire32768',8,value_at_wire_boundary(8,32768),mode=mode,
            purpose='persistent-read bypass control with setup ACK, final state and reopen'))
    assert len(cases)==21 and len({case['label'] for case in cases})==len(cases)
    for case in cases:
        assert case['keys']==64 and case['keys']%case['pipeline']==0
        if case['workload']=='mget':
            assert 0<case['mget_keys']<=MAX_MGET_WIDTH
            assert case['distinct_keys_per_command']<=MAX_DISTINCT_READ_KEYS
    smokes=[cases[2],cases[6],cases[8]]
    return cases,smokes


class UnsupportedTopology(RuntimeError):
    pass


def parse_cpu_list(raw):
    result=set()
    for item in raw.split(','):
        limits=[int(v) for v in item.split('-')]
        result.update(range(limits[0],limits[-1]+1))
    return result


def allocate_topology(topology,allowed,siblings,cpu_max):
    """Pure selection helper; no fallback from the requested physical layout."""
    allowed=sorted(set(allowed))
    groups={}
    for cpu in allowed:
        if cpu not in siblings:
            raise UnsupportedTopology('missing observed thread sibling topology for CPU '+str(cpu))
        group=tuple(sorted(parse_cpu_list(siblings[cpu])))
        if cpu not in group:
            raise UnsupportedTopology('inconsistent sibling topology for CPU '+str(cpu))
        groups.setdefault(group,[]).append(cpu)
    groups=sorted(groups.items(),key=lambda item:item[1][0])
    if any(set(first[0]) & set(second[0]) for index,first in enumerate(groups) for second in groups[index+1:]):
        raise UnsupportedTopology('inconsistent overlapping physical sibling groups')
    quota=None
    if cpu_max:
        limit,period=cpu_max.split()
        if limit!='max':quota=int(limit)/int(period)
    if topology=='isolated':
        if len(groups)<2:
            raise UnsupportedTopology('isolated requires two observed physical sibling groups')
        server=[groups[0][1][0]];client=[groups[1][1][0]]
        selected=groups[:2]
        interpretation='one server logical CPU on one physical core and one client logical CPU on another; TCP4 clients share the client CPU; no 4+4-core scaling claim'
    elif topology=='two-reactor-smt':
        paired=[item for item in groups if len(item[1])>=2]
        if len(paired)<2:
            raise UnsupportedTopology('two-reactor-smt requires two physical groups, each with at least two allowed SMT siblings')
        if quota is not None and quota<2:
            raise UnsupportedTopology('two-reactor-smt requires at least two CPU quota cores for the two-reactor availability contract')
        selected=paired[:2]
        server=[item[1][0] for item in selected]
        client=[item[1][1] for item in selected]
        interpretation='two server CPUs on different physical cores; client CPUs are their SMT siblings, logically disjoint but physically shared; not 8-core isolation; Write stays a single-reactor control'
    else:
        raise ValueError('unknown topology '+topology)
    return dict(topology=topology,allowed=allowed,physical_representatives=[item[1][0] for item in groups],
        thread_sibling_groups={str(cpu):siblings[cpu] for cpu in allowed},
        selected_physical_groups=[dict(observed_siblings=list(group),allowed_siblings=cpus) for group,cpus in selected],
        server_cpus=server,client_cpus=client,cgroup_cpu_max=cpu_max,cpu_quota_cores=quota,
        shared_physical_core=topology=='two-reactor-smt',less_than_eight_independent_cpus=len(groups)<8,
        tcp4_driver_processes=4,tcp4_client_processes_share_cpu=len(client)<4,
        server_maxclients=5,interpretation=interpretation)


def cpu_allocation(topology):
    allowed=sorted(os.sched_getaffinity(0))
    siblings={}
    for cpu in allowed:
        path=Path(f'/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list')
        if not path.exists():
            raise UnsupportedTopology('thread_siblings_list unavailable; physical topology is unproven')
        siblings[cpu]=path.read_text().strip()
    cpu_max=Path('/sys/fs/cgroup/cpu.max')
    raw=cpu_max.read_text().strip() if cpu_max.exists() else None
    return allocate_topology(topology,allowed,siblings,raw)


def schedule(cases,role_names,first_roles):
    return [dict(ordinal=ordinal,pair=pair,case=case,role=role_names[index])
        for ordinal,(pair,case,index) in enumerate(
            (pair,case,index) for case in cases for pair,first in enumerate(first_roles)
            for index in ([0,1] if first=='A' else [1,0]))]
