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
AA_FIRST = ['A','B','B','A']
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


def blueprint(study):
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


def cpu_allocation():
    allowed=sorted(os.sched_getaffinity(0))
    if len(allowed)<2:
        raise RuntimeError('At least two allowed logical CPUs are needed for disjoint server/client affinity; no overlapping fallback')
    groups={}
    topology={}
    for cpu in allowed:
        path=Path(f'/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list')
        siblings=path.read_text().strip() if path.exists() else str(cpu)
        topology[str(cpu)]=siblings
        groups.setdefault(siblings,cpu)
    independent=list(groups.values())
    shared_physical=len(independent)<2
    selected=allowed if shared_physical else independent
    cpu_max=Path('/sys/fs/cgroup/cpu.max')
    raw=cpu_max.read_text().strip() if cpu_max.exists() else None
    quota=None
    if raw:
        limit,period=raw.split()
        if limit!='max':quota=int(limit)/int(period)
    count=min(len(selected),8,max(2,math.ceil(quota)) if quota is not None else 8)
    server_count=min(4,count//2)
    server=selected[:server_count]
    client=selected[server_count:count]
    return dict(allowed=allowed,physical_representatives=independent,thread_sibling_groups=topology,
        server_cpus=server,client_cpus=client,cgroup_cpu_max=raw,cpu_quota_cores=quota,
        shared_physical_core=shared_physical,less_than_eight_independent_cpus=len(independent)<8,
        tcp4_driver_processes=4,tcp4_client_processes_share_cpu=len(client)<4,
        server_maxclients=max(5,len(server)),
        interpretation='same discovered masks/limit for every arm; low-core results do not establish 4-server/4-client-core scaling')


def schedule(cases,role_names,first_roles):
    return [dict(ordinal=ordinal,pair=pair,case=case,role=role_names[index])
        for ordinal,(pair,case,index) in enumerate(
            (pair,case,index) for case in cases for pair,first in enumerate(first_roles)
            for index in ([0,1] if first=='A' else [1,0]))]
