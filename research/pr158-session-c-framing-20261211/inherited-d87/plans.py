"""Frozen C source identities, narrow panels and observed runner CPU allocation."""
import math
import os
from pathlib import Path

BASE = '3207c15d75d926846fde6d3e368d4de81a4dca3d'
REFS = {
    'baseline': dict(commit=BASE, tree='c91a238e945668baa3a291efc6ee47609bcacc4b', chain=[]),
    'tracking': dict(commit='9e426c48db70d85ffaf9a74dccb7d412cedb6b8c',
        tree='126590a1769ab9e477dcb1ccfdebd158a271ec61',
        chain=['4089708b5a3a114181e3151c6bb307414c7e2b89','9e426c48db70d85ffaf9a74dccb7d412cedb6b8c'],
        changed_paths=['crates/nazo-state-server/src/client/tracking.rs',
            'crates/nazo-state-server/src/client/tracking/completion_tests.rs','docs/convergence/source-manifest.json']),
    'header': dict(commit='f6b5e43d8d6f1500807c8bca7a4635d2a0c64f61',
        tree='a0c2ff7d4ff168be55ae4562fb11d365b8742ac8',
        chain=['e1df96cf1cca4562b34f7c2e5a8e238e9f177c08','f6b5e43d8d6f1500807c8bca7a4635d2a0c64f61'],
        changed_paths=['crates/nazo-state-server/src/resp.rs','docs/convergence/source-manifest.json']),
    'array': dict(commit='f8b1f20333d3e535996a6b93324d32ba67ac94cd',
        tree='bb8282962e0d345349877ac49564f5705c6c5252',
        chain=['f8b1f20333d3e535996a6b93324d32ba67ac94cd'],
        changed_paths=['crates/nazo-state-server/src/lib.rs','docs/convergence/source-manifest.json']),
}
AA_FIRST = ['A','B','B','A','A','B']
AB_FIRST = ['A','B','B','A','A','B']
AA_BOUNDS = {'commands_per_second':[.95,1.05], 'cpu_ns':[.95,1.05], 'p99_us':[.85,1.15],
             'client_cpu_ns_per_command':[.95,1.05], 'total_cpu_ns_per_command':[.95,1.05]}
METRICS = (*AA_BOUNDS, 'rss_kib','pss_kib','client_rss_kib','client_pss_kib','total_rss_kib','total_pss_kib')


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


def first_round_blueprint(study):
    cases=[]
    if study=='tracking':
        for state in ('none','peer','self'):
            for surface,pipeline in (('tcp',1),('tcp4',16)):
                cases.append(cell(f'{state}-{surface}-p{pipeline}-resp2',surface=surface,pipeline=pipeline,tracking=state))
        cases.append(cell('peer-tcp4-p16-resp3',surface='tcp4',pipeline=16,protocol=3,tracking='peer',purpose='RESP3 control'))
        for state in ('none','peer'):
            cases.append(cell(f'mixed50-{state}',workload='mixed50',surface='tcp4',pipeline=16,tracking=state))
        for mode in ('write','sync'):
            cases.append(cell(f'{mode}-mixed50-peer',workload='mixed50',surface='tcp4',pipeline=16,tracking='peer',mode=mode,
                              purpose='persistent group mode with mandatory reopen'))
        early=[cases[0],cases[3],cases[5]]
    elif study=='header':
        # Ten narrow cases cover both protocols/pipelines without a full product.
        for index,workload in enumerate(('get','set','nx_fail','mixed50','hash50')):
            for pipeline,protocol in ((1,2 if index%2==0 else 3),(16,3 if index%2==0 else 2)):
                cases.append(cell(f'{workload}-p{pipeline}-resp{protocol}',workload=workload,pipeline=pipeline,protocol=protocol))
        cases.extend([cell('tcp4-get-p16-resp2',surface='tcp4',pipeline=16),
                      cell('tcp4-mixed50-p16-resp3',workload='mixed50',surface='tcp4',pipeline=16,protocol=3)])
        early=[cases[0],cases[3],cases[-1]]
    elif study=='array':
        for boundary in (32768,65536):
            for width in (1,4,8,9,16):
                value=value_at_wire_boundary(width,boundary)
                c=cell(f'mget-n{width}-wire{boundary}-resp{2 if boundary==32768 else 3}',workload='mget',
                    protocol=2 if boundary==32768 else 3,value_bytes=value,keys=32,mget_keys=width,
                    purpose='inline directory' if width<=8 else 'heap-spill control')
                c.update(reply_wire_bytes=array_wire_bytes(width,value),target_wire_boundary=boundary,
                         large_array_entry_eligible=True)
                cases.append(c)
        for width in (8,9):
            value=value_at_wire_boundary(width,32768)
            c=cell(f'tcp4-mget-n{width}-wire32768',workload='mget',surface='tcp4',value_bytes=value,keys=32,mget_keys=width)
            c.update(reply_wire_bytes=array_wire_bytes(width,value),target_wire_boundary=32768,large_array_entry_eligible=True)
            cases.append(c)
        c=cell('mget-n8-below-entry-32764',workload='mget',value_bytes=4086,keys=32,mget_keys=8,purpose='below-32KiB entry negative control')
        c.update(reply_wire_bytes=array_wire_bytes(8,4086),target_wire_boundary=None,large_array_entry_eligible=False)
        cases.append(c)
        early=[cases[2],cases[3],cases[-1]]
    else:
        raise ValueError('unknown study '+study)
    return cases,early


SELECTED = {
    'tracking': ('none-tcp4-p16-resp2','peer-tcp4-p16-resp2','self-tcp4-p16-resp2',
                 'peer-tcp4-p16-resp3','mixed50-peer','write-mixed50-peer','sync-mixed50-peer'),
    'array': ('mget-n4-wire32768-resp2','mget-n8-wire32768-resp2','mget-n16-wire32768-resp2',
              'mget-n8-wire65536-resp3','tcp4-mget-n8-wire32768','tcp4-mget-n9-wire32768',
              'mget-n8-below-entry-32764'),
}


def blueprint(study):
    original,smokes=first_round_blueprint(study)
    by_label={case['label']:case for case in original}
    cases=[by_label[label] for label in SELECTED[study]]
    # All are selected unchanged from the frozen first-round workload geometry.
    # Original three functional smokes remain unchanged, even if a smoke is not
    # in this repeat's narrower performance panel. Smoke is never timed evidence.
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
