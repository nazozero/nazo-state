"""Linux mechanism control, no benchmark. Takes a frozen F3 checkpoint_fault_driver."""
import argparse
import binascii
import errno
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile


def digest(data):
    return hashlib.sha256(data).digest()


def sync_dir(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def save_file(path, data):
    with path.open('xb') as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())


def publish_file(path, data):
    # This control has one publisher per destination. A partial write remains
    # private even if a test process is stopped before the final rename.
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as stage:
        temp = Path(stage.name)
    try:
        with temp.open('wb') as f:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
        os.replace(temp, path)
    finally:
        temp.unlink(missing_ok=True)


def crc32c(data):
    crc = 0xffffffff
    for b in data:
        crc ^= b
        for _ in range(8):
            crc = (crc >> 1) ^ (0x82f63b78 if crc & 1 else 0)
    return crc ^ 0xffffffff


def f3_files(archive):
    selector = (archive / 'epoch.root').read_bytes()
    if len(selector) < 24 or selector[:8] != b'NZWCUT02' or crc32c(selector[:-4]) != int.from_bytes(selector[-4:], 'little'):
        raise ValueError('invalid F3 selector')
    count = int.from_bytes(selector[16:20], 'little')
    if len(selector) != 24 + 12*count:
        raise ValueError('invalid F3 descriptor count')
    lane = int.from_bytes(selector[8:16], 'little') & 1
    image = archive / f'image.{lane}'
    files = {}
    for shard in range(count):
        directory = image / f'shard-{shard}'
        manifest = (directory/'manifest').read_bytes()
        if len(manifest) != 52:
            raise ValueError('invalid shard manifest length')
        suffix = int.from_bytes(manifest[16:24], 'little') & 1
        files[f'shard-{shard}/manifest'] = manifest
        bound = binascii.crc32(manifest)
        for name in (f'snapshot.{suffix}', f'wal.{suffix}'):
            data = (directory/name).read_bytes()
            files[f'shard-{shard}/{name}'] = data
            bound = binascii.crc32(struct.pack('<Q', len(data)), binascii.crc32(data, bound))
        if bound != struct.unpack_from('<I', selector, 28+12*shard)[0]:
            raise ValueError('selected source bytes disagree with published F3 selector')
    return selector, files


def root_bytes(selector, files):
    buf = bytearray(b'AXTEST01')
    buf.extend(struct.pack('<II', len(selector), len(files)))
    buf.extend(selector)
    for name, refs in files.items():
        key = name.encode()
        buf.extend(struct.pack('<HH', len(key), len(refs)))
        buf.extend(key)
        for n, h in refs:
            buf.extend(struct.pack('<Q', n) + h)
    return bytes(buf)


def load_root(path):
    raw = path.read_bytes()
    assert digest(raw).hex() == path.name
    assert raw[:8] == b'AXTEST01'
    sel_len, count = struct.unpack_from('<II', raw, 8)
    selector = raw[16:16 + sel_len]
    pos = 16 + sel_len
    files = {}
    for _ in range(count):
        key_len, ref_count = struct.unpack_from('<HH', raw, pos)
        pos += 4
        name = raw[pos:pos+key_len].decode()
        pos += key_len
        refs = []
        for _ in range(ref_count):
            size, checksum = struct.unpack_from('<Q32s', raw, pos)
            pos += 40
            refs.append((size, checksum))
        files[name] = refs
    assert pos == len(raw)
    return selector, files


def allocated(path):
    return sum(p.stat().st_blocks * 512 for p in path.iterdir() if p.is_file())


def export(capture, dst, prior=None):
    selector, files = f3_files(capture)
    blobdir = dst / 'objects'
    roots = dst / 'roots'
    blobdir.mkdir(parents=True, exist_ok=True)
    roots.mkdir(exist_ok=True)
    prior_files = load_root(roots / prior)[1] if prior else {}
    entries = {}
    transferred = {'snapshot': 0, 'wal': 0, 'manifest': 0}
    prefix_checks = 0
    created = set()
    for name, data in files.items():
        kind = Path(name).name.split('.')[0]
        prior_refs = prior_files.get(name, [])
        refs = []
        off = 0
        # Only a complete content-equal prefix can be reused across captured WALs.
        if kind == 'wal':
            for n, h in prior_refs:
                prefix = data[off:off+n]
                prefix_checks += len(prefix)
                if len(prefix) != n or digest(prefix) != h:
                    break
                refs.append((n, h))
                off += n
        if off < len(data):
            tail = data[off:]
            key = digest(tail)
            obj = blobdir / key.hex()
            if not obj.exists():
                publish_file(obj, tail)
                created.add(key)
                transferred[kind] += len(tail)
            refs.append((len(tail), key))
        entries[name] = refs
    # In a trusted destination verify actual bytes of every distinct object
    # in the selected closure, including reused prefixes and fresh writes.
    verified = set()
    readback = {'new': 0, 'reused': 0}
    for refs in entries.values():
        for n, h in refs:
            if (n,h) in verified:
                continue
            found = (blobdir/h.hex()).read_bytes()
            if len(found) != n or digest(found) != h:
                raise ValueError('destination object length or digest mismatch')
            readback['new' if h in created else 'reused'] += len(found)
            verified.add((n,h))
    sync_dir(blobdir)
    root_data = root_bytes(selector, entries)
    root = digest(root_data).hex()
    publish_file(roots / root, root_data)
    sync_dir(roots)
    sync_dir(dst)
    sync_dir(dst.parent)
    return root, {'source_selected_files_plus_f3_root': sum(map(len, files.values()))+len(selector),
                  'wal_prefix_bytes_hashed_for_reuse': prefix_checks,
                  'new_object_payload': transferred,
                  'destination_objects_read_before_publish': readback,
                  'descriptor_bytes': len(root_data),
                  'transferred_bytes_including_descriptor': sum(transferred.values()) + len(root_data),
                  'reachable_payload_bytes_at_cut': sum(map(len, files.values())),
                  'ordered_object_refs': sum(map(len, entries.values())),
                  'all_retained_object_bytes': sum(x.stat().st_size for x in blobdir.iterdir()),
                  'retained_blocks_in_regular_files': allocated(blobdir)+allocated(roots)}


def restore(archive_repo, root, dst, driver, tag, pad):
    selector, files = load_root(archive_repo/'roots'/root)
    native = dst / 'native'
    native.mkdir()
    lane = int.from_bytes(selector[8:16], 'little') & 1
    image = native / f'image.{lane}'
    total = 0
    for name, refs in files.items():
        path = image / name
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open('xb') as out:
            for n, h in refs:
                data = (archive_repo/'objects'/h.hex()).read_bytes()
                assert len(data) == n and digest(data) == h
                out.write(data)
                total += len(data)
    save_file(native/'epoch.root', selector)
    live = dst/'restored'
    subprocess.run([driver,'check',live,native,str(tag),str(pad)],check=True,timeout=20)
    return {'references_data_read':total,'native_archive_materialized':total+len(selector),
            'fresh_writable_file_bytes':sum(p.stat().st_size for p in live.rglob('*') if p.is_file()),
            'verified_fields_or_absence':8}


def prune(dst, keep):
    roots = dst/'roots'
    objects = dst/'objects'
    keep_hashes = set()
    for root in keep:
        for refs in load_root(roots/root)[1].values():
            keep_hashes.update(h.hex() for _, h in refs)
    # This control has one exclusive owner and has already finished its readers.
    for path in roots.iterdir():
        if path.name not in keep:
            path.unlink()
    sync_dir(roots)
    removed = 0
    for path in objects.iterdir():
        if path.name not in keep_hashes:
            removed += path.stat().st_size
            path.unlink()
    sync_dir(objects)
    return {'removed_payload_bytes':removed,'remaining_regular_file_allocation': allocated(roots)+allocated(objects)}


def run(driver, source_directory, other_device):
    with tempfile.TemporaryDirectory(dir=source_directory) as source_tmp, tempfile.TemporaryDirectory(dir=other_device) as target_tmp:
        source, target = Path(source_tmp), Path(target_tmp)
        assert source.stat().st_dev != target.stat().st_dev
        receipt = {'source_fs_type':subprocess.check_output(['findmnt','--first-only','-n','-o','FSTYPE','-T',source],text=True).strip(),
                   'target_fs_type':subprocess.check_output(['findmnt','--first-only','-n','-o','FSTYPE','-T',target],text=True).strip(),
                   'source_st_dev':source.stat().st_dev,'target_st_dev':target.stat().st_dev,
                   'driver_sha256':digest(driver.read_bytes()).hex(),'generator':'F3 580dcb8f checkpoint_fault_driver'}
        baseline = source / 'hardlink-probe'
        baseline.touch()
        try:
            os.link(baseline,target/'hardlink')
        except OSError as exc:
            assert exc.errno == errno.EXDEV
            receipt['hardlink_errno'] = 'EXDEV'
        else:
            raise AssertionError('hard link unexpectedly succeeded')
        operations = [('first','rotate 10\nset 1',1,10),
                      ('sparse_overwrite','set 3',3,10),
                      ('delete_old_key_insert_new','set 2',2,10),
                      ('unchanged','',2,10),
                      ('snapshot_rotation','rotate 11',2,11)]
        live, capture = source/'live', source/'capture'
        dst, fresh = target/'objects-with-history', target/'fresh-export'
        snapshots = []
        for name, actions, tag, pad in operations:
            script = (actions+'\n' if actions else '')+'save\nquit\n'
            job = subprocess.run([driver,'session',live,capture],input=script,text=True,
                                 check=True,capture_output=True,timeout=20)
            key, measured = export(capture,dst,snapshots[-1][0] if snapshots else None)
            measured.update(case=name,f3_cuts=[line for line in job.stdout.splitlines() if line.startswith('SAVED')][0])
            snapshots.append((key,tag,pad,measured))
            if name == 'delete_old_key_insert_new':
                fresh_key, fresh_row = export(capture,fresh)
            if name == 'unchanged':
                bad = target/'corrupt-clone'
                shutil.copytree(fresh, bad)
                roots = bad/'roots'
                before = set(roots.iterdir())
                selected = load_root(roots/fresh_key)[1]
                victim_n, victim_h = next(refs[0] for name,refs in selected.items() if '/wal.' in name)
                victim = bad/'objects'/victim_h.hex()
                with victim.open('r+b') as f:
                    first = f.read(1)[0]
                    f.seek(0)
                    f.write(bytes([first ^ 1]))
                    f.flush()
                    os.fsync(f.fileno())
                try:
                    export(capture,bad,fresh_key)
                except ValueError as exc:
                    if str(exc) != 'destination object length or digest mismatch':
                        raise
                else:
                    raise AssertionError('target corruption was accepted by exporter')
                assert set(roots.iterdir()) == before
                receipt['unchanged_export_with_corrupt_destination'] = {
                    'same_length_bytes': victim_n, 'before_roots':len(before),
                    'after_roots':len(list(roots.iterdir())), 'failure':'destination object length or digest mismatch'}
        shutil.rmtree(capture)
        shutil.rmtree(live)
        assert not live.exists() and not capture.exists()
        for key, tag, pad, row in snapshots:
            with tempfile.TemporaryDirectory(dir=target) as scratch:
                row['restore_after_source_removal'] = restore(dst,key,Path(scratch),driver,tag,pad)
        with tempfile.TemporaryDirectory(dir=target) as scratch:
            fresh_row['restore_after_source_removal'] = restore(fresh,fresh_key,Path(scratch),driver,2,10)
        receipt['points'] = [s[3] for s in snapshots]
        receipt['same_cut_empty_destination'] = fresh_row
        receipt['retire_everything_except_compacted_latest'] = prune(dst,[snapshots[-1][0]])
        with tempfile.TemporaryDirectory(dir=target) as scratch:
            receipt['after_gc_restore'] = restore(dst,snapshots[-1][0],Path(scratch),driver,2,11)
        return receipt


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('driver', type=Path)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--target', type=Path, required=True)
    a = parser.parse_args()
    print(json.dumps(run(a.driver.resolve(),a.source,a.target),indent=2))
