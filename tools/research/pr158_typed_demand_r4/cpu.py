"""Three unchanged guest-topology functions from the original D controller."""
import hashlib
from pathlib import Path
import re
from lua_demand_analyze import require


def cpu_list(text):
    """Parse the kernel's list/range notation, keeping its raw text elsewhere."""
    value = text.strip()
    require(re.fullmatch(r'[0-9]+(?:-[0-9]+)?(?:,[0-9]+(?:-[0-9]+)?)*', value) is not None,
        'invalid guest CPU sibling list')
    result = []
    for item in value.split(','):
        bounds = item.split('-')
        first, last = int(bounds[0]), int(bounds[-1])
        require(first <= last and last <= 1_048_575, 'invalid or unbounded guest CPU range')
        result.extend(range(first, last + 1))
    require(len(result) == len(set(result)), 'duplicate guest CPU sibling')
    return sorted(result)


def guest_cpu_topology(allowed, sysfs_root=Path('/sys/devices/system/cpu')):
    """Observe only allowed guest CPUs; never infer host physical isolation.

    Return even a one-group observation so the caller can retain it before
    rejecting that runner. No product is started during topology discovery.
    """
    require(bool(allowed) and all(type(cpu) is int and cpu >= 0 for cpu in allowed)
        and len(allowed) == len(set(allowed)), 'invalid allowed CPU affinity')
    allowed = sorted(allowed)
    cpus, groups = {}, {}
    for cpu in allowed:
        files = {}
        for name in ('physical_package_id', 'core_id', 'thread_siblings_list'):
            path = Path(sysfs_root) / f'cpu{cpu}' / 'topology' / name
            with path.open('rb') as stream:
                raw = stream.read(4097)
            require(0 < len(raw) <= 4096, 'missing or oversized guest topology file: ' + str(path))
            files[name] = {'path': str(path), 'text': raw.decode('ascii'), 'bytes': len(raw),
                'sha256': hashlib.sha256(raw).hexdigest()}
        ids = {}
        for name in ('physical_package_id', 'core_id'):
            value = files[name]['text'].strip()
            require(re.fullmatch(r'0|[1-9][0-9]*', value) is not None,
                'unknown or invalid guest topology identifier: ' + name)
            ids[name] = int(value)
        siblings = cpu_list(files['thread_siblings_list']['text'])
        require(cpu in siblings, 'guest CPU absent from its sibling list')
        cpus[str(cpu)] = {**ids, 'thread_siblings_list': siblings, 'files': files}
        groups.setdefault((ids['physical_package_id'], ids['core_id']), []).append(cpu)
    ordered = [{'package_id': package, 'core_id': core, 'cpus': members}
        for (package, core), members in sorted(groups.items())]
    allowed_set = set(allowed)
    for group in ordered:
        for cpu in group['cpus']:
            require(set(cpus[str(cpu)]['thread_siblings_list']) & allowed_set == set(group['cpus']),
                'allowed guest siblings disagree with package/core mapping')
    return {'schema': 'pr158.lua-demand-cpu-topology.v1',
        'scope': 'Linux guest sysfs only; no host physical exclusivity claim',
        'allowed_cpus': allowed, 'cpus': cpus, 'groups': ordered,
        'server_cpus': [cpu for group in ordered[:-1] for cpu in group['cpus']],
        'driver_cpus': list(ordered[-1]['cpus'])}


def require_guest_partition(topology):
    require(len(topology['groups']) >= 2,
        'at least two observed guest package/core groups required for server/driver isolation')
    return (','.join(map(str, topology['server_cpus'])),
        ','.join(map(str, topology['driver_cpus'])))
