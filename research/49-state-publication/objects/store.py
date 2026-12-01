"""Single-process protocol demonstrator. The enclosing application owns the directory."""
import contextlib
import fcntl
import hashlib
import os
import pathlib
import struct
import tempfile
import threading

MAGIC = b"NZOOBJ01"
DELETED = (1 << 32) - 1
HEADER = struct.Struct("<8sI")
ENTRY = struct.Struct("<QQI")  # key, per-key version, bytes or tombstone
KEEP = object()


def encode(changes):
    pieces = [HEADER.pack(MAGIC, len(changes))]
    for key, version, value in changes:
        pieces.append(ENTRY.pack(key, version, DELETED if value is None else len(value)))
        if value is not None:
            if len(value) >= DELETED:
                raise ValueError("value too large")
            pieces.append(value)
    return b"".join(pieces)


def decode(data):
    if len(data) < HEADER.size:
        raise ValueError("short object header")
    magic, count = HEADER.unpack_from(data)
    if magic != MAGIC or count == 0 or count > (len(data)-HEADER.size)//ENTRY.size:
        raise ValueError("invalid object header")
    seen = set()
    pos = HEADER.size
    for _ in range(count):
        key, version, size = ENTRY.unpack_from(data, pos)
        pos += ENTRY.size
        if key in seen or version == 0:
            raise ValueError("duplicate key or zero version")
        seen.add(key)
        if size == DELETED:
            value = None
        else:
            if size > len(data)-pos:
                raise ValueError("short value")
            value = data[pos:pos+size]
            pos += size
        yield key, version, value
    if pos != len(data):
        raise ValueError("trailing data")


class Store:
    """Integer keys, bytes plus tombstone, bounded number of volatile locks, one process."""
    def __init__(self, path):
        self.path = pathlib.Path(path)
        self.dirfd = os.open(path, os.O_DIRECTORY | os.O_RDONLY)
        self.failed = False
        self.locks = [threading.Lock() for _ in range(32)]
        self.state = {}  # key -> (per-key revision, value-or-tombstone, immutable filename)
        try:
            fcntl.flock(self.dirfd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            # Transient locators verify overlapping projection revisions even when
            # a newer value already dominates them. Reread only equal revisions.
            locations = {}
            for path in self.path.iterdir():
                if path.name.startswith("staging-"):
                    path.unlink()  # unpublished or redundant hard link
                    continue
                data = path.read_bytes()
                digest = hashlib.sha256(data).hexdigest()
                if path.name != digest + ".obj":
                    raise ValueError("unexpected file or invalid committed-object digest")
                pos = HEADER.size
                for key, rev, value in decode(memoryview(data)):
                    pos += ENTRY.size
                    length = None if value is None else len(value)
                    previous = locations.get((key, rev))
                    if previous is None:
                        locations[(key, rev)] = path, pos, length
                    else:
                        other, offset, old_length = previous
                        if length != old_length:
                            raise ValueError("conflicting values at one revision")
                        if length is not None:
                            with other.open("rb") as f:
                                f.seek(offset)
                                if f.read(length) != value:
                                    raise ValueError("conflicting values at one revision")
                    pos += length or 0
                    cur = self.state.get(key)
                    if cur is None or rev > cur[0]:
                        self.state[key] = rev, None if value is None else bytes(value), path.name
                    elif rev == cur[0] and path.name < cur[2]:
                        self.state[key] = rev, cur[1], path.name
            # Seal surviving installed names, including any complete in-flight object,
            # before issuing new operations or garbage-collecting its predecessors.
            os.fsync(self.dirfd)
        except BaseException:
            os.close(self.dirfd)
            raise

    def close(self):
        # Close also works on a poisoned handle. Fence admitted operations before
        # releasing exclusivity; a closed file descriptor number may be reused.
        with contextlib.ExitStack() as stack:
            for lock in self.locks:
                stack.enter_context(lock)
            fd, self.dirfd = self.dirfd, None
            if fd is not None:
                os.close(fd)

    def healthy(self):
        if self.dirfd is None:
            raise OSError("store is closed")
        if self.failed:
            raise OSError("uncertain storage error, reopen required")

    @contextlib.contextmanager
    def locked(self, shards):
        with contextlib.ExitStack() as stack:
            for shard in sorted(set(shards)):
                stack.enter_context(self.locks[shard])
            self.healthy()
            yield

    def transaction(self, keys, transform, hook=lambda stage: None):
        # Freeze the declaration before user code receives control.
        keys = tuple(keys)
        if any(type(k) is not int or not 0 <= k < (1 << 64) for k in keys):
            raise ValueError("keys must be u64 integers")
        if len(set(keys)) != len(keys):
            raise ValueError("keys must be distinct")
        with self.locked([k % len(self.locks) for k in keys]):
            cur = [self.state.get(k, (0, None, None)) for k in keys]
            updates, result = transform(tuple(row[1] for row in cur))
            updates = tuple(updates)
            if len(updates) != len(cur):
                raise ValueError("change arity")
            changes = []
            for k, (revision, old, _), value in zip(keys, cur, updates):
                if value is KEEP or (value is None and old is None):
                    continue
                if value is not None and type(value) is not bytes:
                    raise TypeError("value must be immutable bytes")
                changes.append((k, revision + 1, value))
            if not changes:
                return result
            data = encode(changes)
            name = hashlib.sha256(data).hexdigest() + ".obj"
            try:
                self.install(data, name, hook)
                for key, revision, value in changes:
                    self.state[key] = revision, value, name
                hook("published")
            except BaseException:
                self.failed = True
                raise
            # Previously admitted independent operations have their own durable proof.
            return result

    def install(self, data, name, hook):
        with tempfile.NamedTemporaryFile(dir=self.path, prefix="staging-", delete=False) as f:
            hook("created")
            if f.write(data) != len(data):
                raise OSError("short staging write")
            f.flush()
            hook("written")
            os.fsync(f.fileno())
            hook("file-synced")
        try:
            os.link(f.name, self.path / name)
        except FileExistsError:
            # Retrying a projection after interruption may find the intact replacement.
            if (self.path / name).read_bytes() != data:
                raise ValueError("existing object differs from its digest name")
        hook("linked")
        os.unlink(f.name)
        hook("temp-unlinked")
        os.fsync(self.dirfd)
        hook("dir-synced")

    def project(self, name, hook=lambda stage: None):
        # Explicit single-object maintenance. Use the latest owners, including deletes.
        # All declared-key operations are excluded during selector changes and removal.
        with self.locked(range(len(self.locks))):
            try:
                return self._project_locked(name, hook)
            except BaseException:
                self.failed = True
                raise

    def _project_locked(self, name, hook, checked=None):
        src = self.path / name
        if checked is None:
            raw = src.read_bytes()
            if hashlib.sha256(raw).hexdigest() + ".obj" != name:
                raise ValueError("invalid source digest")
            entries = list(decode(memoryview(raw)))
        else:
            raw, entries = checked
        live = [row for row in entries if self.state[row[0]][2] == name]
        if not live or len(live) == len(entries):
            return 0  # ordinary collect handles an already-redundant source
        replacement = encode(live)
        target = hashlib.sha256(replacement).hexdigest() + ".obj"
        try:
            self.install(replacement, target, hook)
            # Equal revisions and values during overlap. Only the ownership changes.
            for key, rev, _ in live:
                self.state[key] = rev, self.state[key][1], target
            hook("reassigned")
            src.unlink()
            hook("old-unlinked")
            os.fsync(self.dirfd)
            hook("retired")
        except BaseException:
            self.failed = True
            raise
        return len(replacement)


    def collect(self, hook=lambda stage: None, *, weighted=False):
        # Stop-the-world research control; this cost must be paid or redesigned.
        with self.locked(range(len(self.locks))):
            current = {}
            for _, value, owner in self.state.values():
                current[owner] = current.get(owner, 0) + ENTRY.size + (0 if value is None else len(value))
            copied = projected = inspected = 0
            try:
                # First remove only the nonowners in this stable snapshot. A later
                # projection can reinstate one of these names as a current owner.
                # Never apply this old deletion set after any ownership transfer.
                for path in sorted(self.path.glob("*.obj")):
                    inspected += 1
                    if path.name not in current:
                        path.unlink()
                        hook("gc-unlinked")
                if weighted:
                    for name, live in sorted(current.items()):
                        weight = (self.path / name).stat().st_size - HEADER.size
                        if weight - live >= live:
                            n = self._project_locked(name, hook)
                            if n:
                                projected += 1
                                copied += n - HEADER.size
                os.fsync(self.dirfd)
                hook("gc-dir-synced")
                return {"inspected_files": inspected, "projected_objects": projected, "copied_component_bytes": copied}
            except BaseException:
                self.failed = True
                raise
