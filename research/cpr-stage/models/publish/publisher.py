"""Single-publisher snapshot publication research prototype; Linux only."""
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import uuid

MAGIC = b"EPCUT001"
HEADER = struct.Struct(">8sQ")
MANIFEST_MAGIC = b"EPMAN001"
MANIFEST_HEADER = struct.Struct(">8sQ32s")
CHUNK = 1024 * 1024

class InvalidStore(Exception):
    pass

def sync_dir(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)

def manifest_bytes(gen, files):
    payload = (json.dumps({"version": 1, "generation": gen, "files": files}, sort_keys=True, separators=(",", ":")) + "\n").encode()
    return MANIFEST_HEADER.pack(MANIFEST_MAGIC, len(payload), hashlib.sha256(payload).digest()) + payload

def write_all(fd, data):
    view = memoryview(data)
    while view:
        n = os.write(fd, view)
        if n <= 0:
            raise OSError("short write")
        view = view[n:]

def write_manifest(root, gen, files, hook=lambda _: None):
    name = ".manifest-" + uuid.uuid4().hex + ".tmp"
    fd = os.open(root / name, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    try:
        write_all(fd, manifest_bytes(gen, files))
        os.fsync(fd)
    finally:
        os.close(fd)
    hook("before_rename")
    os.replace(root / name, root / "manifest.json")
    hook("after_rename")
    sync_dir(root)
    hook("after_dir_sync")

def create(root):
    root = Path(root)
    root.mkdir()  # Explicit new directory only, no implicit initialization.
    sync_dir(root.parent)
    write_manifest(root, 0, [])
    return Store(root)

class Store:
    def __init__(self, root):
        self.root = Path(root)
        self.inspect()  # Existing directory without a valid manifest is never initialized.

    def inspect(self):
        try:
            with (self.root / "manifest.json").open("rb") as f:
                header = f.read(MANIFEST_HEADER.size)
                if len(header) != MANIFEST_HEADER.size:
                    raise ValueError("incomplete manifest header")
                magic, length, digest = MANIFEST_HEADER.unpack(header)
                if magic != MANIFEST_MAGIC:
                    raise ValueError("invalid manifest magic")
                payload = f.read()
            if len(payload) != length or hashlib.sha256(payload).digest() != digest:
                raise ValueError("manifest length or sha256 mismatch")
            m = json.loads(payload)
            if set(m) != {"version", "generation", "files"} or m["version"] != 1:
                raise ValueError("invalid manifest format")
            gen = m["generation"]
            if type(gen) is not int or not 0 <= gen < 2**64 or not isinstance(m["files"], list):
                raise ValueError("invalid generation or files")
            if (gen == 0) != (len(m["files"]) == 0):
                raise ValueError("empty generation mismatch")
            seen = set()
            for item in m["files"]:
                if set(item) != {"name", "length", "sha256"}:
                    raise ValueError("invalid file record")
                name, length, digest = item["name"], item["length"], item["sha256"]
                if not isinstance(name, str) or not re.fullmatch(rf"g{gen:020d}-[0-9a-f]{{32}}\.dat", name) or name in seen:
                    raise ValueError("invalid file name/generation")
                if type(length) is not int or length < 0 or not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest):
                    raise ValueError("invalid length/digest")
                seen.add(name)
                h = hashlib.sha256()
                with (self.root / name).open("rb") as f:
                    header = f.read(HEADER.size)
                    if len(header) != HEADER.size or HEADER.unpack(header) != (MAGIC, gen):
                        raise ValueError("file generation mismatch")
                    h.update(header)
                    total = 0
                    while chunk := f.read(CHUNK):
                        total += len(chunk)
                        h.update(chunk)
                if total != length or h.hexdigest() != digest:
                    raise ValueError("file length or sha256 mismatch")
            return m
        except (OSError, ValueError, TypeError, KeyError, json.JSONDecodeError, struct.error) as e:
            raise InvalidStore(str(e)) from e

    def publish(self, source_paths, hook=lambda _: None):
        # Sources must all be complete immutable snapshots of the same cut.
        # The caller owns that provenance; this layer cannot prove it.
        current = self.inspect()
        gen = current["generation"] + 1
        if gen >= 2**64:
            raise OverflowError("generation exhausted")
        sources = list(source_paths)
        if not sources:
            raise ValueError("at least one source required")
        files = []
        for src in sources:
            name = f"g{gen:020d}-{uuid.uuid4().hex}.dat"
            fd = os.open(self.root / name, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            h = hashlib.sha256()
            length = 0
            try:
                header = HEADER.pack(MAGIC, gen)
                write_all(fd, header)
                h.update(header)
                with open(src, "rb") as f:
                    while chunk := f.read(CHUNK):
                        write_all(fd, chunk)
                        h.update(chunk)
                        length += len(chunk)
                os.fsync(fd)
            finally:
                os.close(fd)
            files.append({"name": name, "length": length, "sha256": h.hexdigest()})
        sync_dir(self.root)  # data-file directory entries must precede manifest publication
        hook("after_data_sync")
        write_manifest(self.root, gen, files, hook)
        return gen
