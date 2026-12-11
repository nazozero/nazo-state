"""Copy exactly the three executed main ELFs, outside all timed windows."""
import hashlib
import json
from pathlib import Path
import shutil

MAX_ARCHIVE_BYTES = 512 * 1024 * 1024
FREE_RESERVE_BYTES = 64 * 1024 * 1024
ROLES = ('baseline-service', 'candidate-service', 'common-wire')


def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def check(ok, message):
    if not ok:
        raise ValueError('executed ELF evidence: ' + message)


def record(path):
    path = Path(path).resolve()
    with path.open('rb') as stream:
        check(stream.read(4) == b'\x7fELF', 'missing ELF magic: ' + str(path))
    return dict(path=str(path), sha256=digest(path), bytes=path.stat().st_size)


def archive(output, sources):
    """Add only newly available roles, before their first study execution."""
    output = Path(output)
    check(sources and set(sources) <= set(ROLES), 'only declared primary roles may be archived')
    output.mkdir(exist_ok=True)
    existing = json.loads((output/'archive.json').read_text()) if (output/'archive.json').exists() else None
    originals = dict(existing['original']) if existing else {}
    copies = dict(existing['copies']) if existing else {}
    check(not set(sources).intersection(originals), 'refuse overwriting a previously frozen role')
    for role in originals:
        check(record(originals[role]['path']) == originals[role] and record(copies[role]['path']) == copies[role],
              role + ' prior bytes changed before a later archive stage')
    additions = {role: record(item['path']) for role, item in sources.items()}
    for role in additions:
        check(additions[role]['sha256'] == sources[role]['sha256'], role + ' disagrees with actual build manifest')
    needed = sum(item['bytes'] for item in additions.values())
    total = needed + sum(item['bytes'] for item in originals.values())
    available = shutil.disk_usage(output).free
    index = len(list(output.glob('stage-*.json'))) + 1
    stage = dict(schema='session-c-executed-elf-evidence-v2', complete=False,
                 added_roles=list(additions), original=additions, bytes_to_copy=needed,
                 maximum_archive_bytes=MAX_ARCHIVE_BYTES, cumulative_body_bytes=total,
                 free_reserve_bytes=FREE_RESERVE_BYTES, free_bytes_before=available,
                 enough_space=total <= MAX_ARCHIVE_BYTES and available >= needed + FREE_RESERVE_BYTES,
                 timing_scope='incremental body capture before this role first executes in any gate')
    stage_path = output/f'stage-{index:02d}.json'
    check(not stage_path.exists(), 'refuse replacing an earlier archive attempt')
    stage_path.write_text(json.dumps(stage, indent=2)+'\n')
    check(stage['enough_space'], 'actual free space or 512 MiB cumulative body cap failed; no hash-only fallback')
    for role, item in additions.items():
        source, target = Path(item['path']), output/(role+'.elf')
        check(not target.exists(), 'archive body already exists without a completed role receipt')
        shutil.copyfile(source, target)
        target.chmod(0o555)
        frozen = record(target)
        check(frozen['sha256'] == item['sha256'] == digest(source), role + ' changed during copy')
        check(frozen['bytes'] == item['bytes'], role + ' body length changed')
        check((target.stat().st_dev, target.stat().st_ino) != (source.stat().st_dev, source.stat().st_ino),
              role + ' evidence shares mutable origin inode')
        originals[role], copies[role] = item, frozen
    stage.update(complete=True, copies={role: copies[role] for role in additions},
                 free_bytes_after=shutil.disk_usage(output).free)
    stage_path.write_text(json.dumps(stage, indent=2)+'\n')
    value = dict(schema=stage['schema'], complete=set(originals) == set(ROLES),
                 original=originals, copies=copies, roles=list(ROLES),
                 missing_roles=sorted(set(ROLES)-set(originals)), total_bytes=total,
                 maximum_archive_bytes=MAX_ARCHIVE_BYTES, free_reserve_bytes=FREE_RESERVE_BYTES,
                 stages=[])
    # stage JSON is not an ELF, so its receipt is computed without ELF magic.
    value['stages'] = ([*existing['stages']] if existing else []) + [
        dict(path=str(stage_path.resolve()), sha256=digest(stage_path), bytes=stage_path.stat().st_size)]
    (output/'archive.json').write_text(json.dumps(value, indent=2)+'\n')
    return stage_path


def require_complete(output):
    output = Path(output)
    value = json.loads((output/'archive.json').read_text())
    check(value['complete'] and set(value['copies']) == set(ROLES), 'all three primary bodies are required before performance')
    for role in ROLES:
        check(record(value['original'][role]['path']) == value['original'][role]
              and record(value['copies'][role]['path']) == value['copies'][role], role + ' changed before performance')
    return output/'archive.json'


def verify_after(output):
    output = Path(output)
    plan = json.loads((output/'archive.json').read_text())
    check(plan['original'], 'no role was successfully archived')
    observed = {}
    for role in plan['original']:
        before, copy = plan['original'][role], plan['copies'][role]
        observed[role] = dict(original=record(before['path']), copy=record(copy['path']))
        check(observed[role]['original'] == before and observed[role]['copy'] == copy,
              role + ' bytes changed during study')
    result = dict(schema=plan['schema'], complete=True, archive_complete=plan['complete'],
                  missing_roles=plan['missing_roles'], pre_archive_sha256=digest(output/'archive.json'),
                  roles=observed, timing_scope='final verification after successful panels or a retained failure; no missing role is inferred')
    target = output/'after.json'
    check(not target.exists(), 'refuse overwriting prior post-panel verification')
    target.write_text(json.dumps(result, indent=2)+'\n')
    return target
