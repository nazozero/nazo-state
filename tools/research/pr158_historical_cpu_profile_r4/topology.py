"""Exact inherited topology function; no host-exclusivity claim."""
import os
from pathlib import Path


def topology():
    allowed = sorted(os.sched_getaffinity(0))
    if len(allowed) < 2:
        raise RuntimeError('two disjoint logical CPU masks are required')
    rows, groups = [], {}
    for cpu in allowed:
        directory = Path(f'/sys/devices/system/cpu/cpu{cpu}/topology')
        row = {'cpu': cpu}
        for name in ('physical_package_id', 'core_id', 'thread_siblings_list'):
            path = directory/name
            row[name] = path.read_text().strip() if path.exists() else None
        identity = (row['physical_package_id'], row['core_id'])
        groups.setdefault(identity if None not in identity else ('unknown', cpu), []).append(cpu)
        rows.append(row)
    physical = list(groups.values())
    if len(physical) >= 2:
        cut = max(1, len(physical)//2)
        server = [cpu for group in physical[:cut] for cpu in group]
        client = [cpu for group in physical[cut:] for cpu in group]
        disjoint = all(row['core_id'] is not None and row['physical_package_id'] is not None for row in rows)
    else:
        cut = len(allowed)//2
        server, client, disjoint = allowed[:cut], allowed[cut:], False
    return dict(allowed=allowed, logical_topology=rows, server_cpus=server,
                client_cpus=client, disjoint_physical_cores=disjoint,
                physical_host_exclusivity_proven=False)
