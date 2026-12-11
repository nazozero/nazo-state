#!/usr/bin/env python3
"""Single-stream original evidence reader; no producer imports or execution.

The archive implementation hashes each original member while reading to EOF
(therefore also checking ZIP CRC), and never runs testzip before rereading it.
The cache implementation explicitly inherits a previously recorded stream/CRC
proof. It rechecks cached bytes, not the compressed archive or ZIP CRC.
"""
import hashlib
import json
from pathlib import Path, PurePosixPath
import stat
import zipfile


def sha(value):
    return hashlib.sha256(value).hexdigest()


def need(value, label):
    if not value:
        # Match the Evidence protocol's ordinary data-error boundary. Consumers
        # can retain a bad/missing observation without losing the entire prefix.
        raise ValueError(label)


def integer(value):
    return type(value) is int and value >= 0


def relative(value):
    need(isinstance(value, str) and value and "\\" not in value,
         "nonempty POSIX member name")
    path = PurePosixPath(value)
    need(bool(path.parts) and not path.is_absolute() and path.as_posix() == value
         and all(x not in (".", "..", "") for x in path.parts),
         "canonical relative member name")
    return value


def decode_json(raw):
    def pairs(rows):
        answer = {}
        for key, value in rows:
            need(key not in answer, "duplicate JSON key: " + key)
            answer[key] = value
        return answer

    def invalid(value):
        raise AssertionError("nonfinite JSON token: " + value)

    return json.loads(raw, object_pairs_hook=pairs, parse_constant=invalid)


def file_identity(path):
    h = hashlib.sha256()
    size = 0
    with Path(path).open("rb") as stream:
        while block := stream.read(1024 * 1024):
            size += len(block)
            h.update(block)
    return dict(bytes=size, sha256=h.hexdigest())


class Evidence:
    """Small JSON/logs are retained; large binary bodies remain hash-only.

    Binary callers must read a needed response before requesting hash-only body
    verification. A second uncached decode is rejected, rather than silently
    decompressing a large body twice. All original member identities remain.
    """
    MAX_READ = 32 * 1024 * 1024
    TEXT_SUFFIXES = (".json", ".txt", ".log", ".py", ".rs", ".md", ".lua", ".yml")

    def __init__(self):
        self.names = ()
        self.proofs = {}
        self._cache = {}
        self._json = {}
        self.attempted = set()
        self.member_failures = {}
        self.checks = 0

    def check(self, value, label):
        self.checks += 1
        need(value, label)

    def _stream(self, name):
        raise NotImplementedError

    def _expected(self, name):
        raise NotImplementedError

    def _consume(self, name, retain):
        relative(name)
        self.check(name in self.names, "original member exists: " + name)
        self.check(name not in self.attempted, "no repeated member stream, including a failed first attempt: " + name)
        self.check(name not in self.proofs, "no repeated member stream: " + name)
        expected = self._expected(name)
        self.check(integer(expected["bytes"]), "member byte length")
        if retain:
            self.check(expected["bytes"] <= self.MAX_READ,
                       "bounded semantic read; large bodies use streaming proof: " + name)
        h, size, magic, chunks = hashlib.sha256(), 0, b"", []
        self.attempted.add(name)
        try:
            with self._stream(name) as stream:
                while block := stream.read(1024 * 1024):
                    h.update(block)
                    size += len(block)
                    if len(magic) < 4:
                        magic = (magic + block)[:4]
                    if retain:
                        chunks.append(block)
            proof = dict(bytes=size, sha256=h.hexdigest(), first4_hex=magic.hex())
            self.check(size == expected["bytes"], "complete member length: " + name)
            if "sha256" in expected:
                self.check(proof["sha256"] == expected["sha256"], "exact cached member digest: " + name)
            if "first4_hex" in expected:
                self.check(proof["first4_hex"] == expected["first4_hex"], "member magic: " + name)
        except Exception as error:
            self.member_failures[name] = dict(error=repr(error), streamed_prefix_bytes=size,
                                               streamed_prefix_sha256=h.hexdigest(), complete=False)
            raise ValueError("original member stream failed once: " + name + ": " + repr(error)) from error
        self.proofs[name] = proof
        if retain:
            value = b"".join(chunks)
            if name.endswith(self.TEXT_SUFFIXES):
                self._cache[name] = value
            return value
        return proof

    def read(self, name):
        if name in self._cache:
            return self._cache[name]
        return self._consume(name, True)

    def json(self, name):
        if name not in self._json:
            self._json[name] = decode_json(self.read(name))
        return self._json[name]

    def body(self, name):
        if name not in self.proofs:
            # The independent metrics consumer records body identity before
            # reading its JSON. Retain text in that *same* stream; large ELF and
            # response binaries still remain hash-only unless read semantically.
            self._consume(name, name.endswith(self.TEXT_SUFFIXES)
                          and self._expected(name)["bytes"] <= self.MAX_READ)
        return dict(self.proofs[name])

    def verify_remaining(self):
        for name in self.names:
            if name in self.member_failures:
                continue
            try:
                self.body(name)
            except ValueError:
                # Preserve every independent original first attempt. Do not
                # abandon or retry the rest merely because one member failed.
                if name not in self.member_failures:
                    raise
        self.check(not self.member_failures, "original member failures retained; no retry or complete acceptance")
        self.check(set(self.proofs) == set(self.names), "every original member verified")

    def inventory(self):
        value = self.json("inventory.json")
        rows = value["files"]
        self.check(isinstance(rows, list), "inventory file list")
        mapping = {relative(row["path"]): row for row in rows}
        self.check(len(mapping) == len(rows), "unique original inventory paths")
        self.check(set(mapping) == set(self.names) - {"inventory.json"},
                   "inventory binds exact original archive membership")
        self.verify_remaining()
        for name, row in mapping.items():
            self.check({k: row[k] for k in ("bytes", "sha256")} ==
                       {k: self.proofs[name][k] for k in ("bytes", "sha256")},
                       "inventory member digest: " + name)
        return dict(files=len(rows), members=len(self.names),
                    verified_members=len(self.proofs), scope=self.scope)

    def close(self):
        pass


class CachedStreamEvidence(Evidence):
    """Use an already streamed original artifact without reopening its ZIP."""
    def __init__(self, cache, proof_path, proof_sha256):
        super().__init__()
        self.root = Path(cache).resolve()
        raw = Path(proof_path).read_bytes()
        self.check(sha(raw) == proof_sha256, "frozen original stream proof body")
        self.stream_proof = decode_json(raw)
        self.rows = {relative(x["name"]): x for x in self.stream_proof["all_members"]}
        self.check(len(self.rows) == len(self.stream_proof["all_members"])
                   == self.stream_proof["members_read_once"], "unique original stream proof members")
        self.check(all(x.get("retained_text") is True for x in self.rows.values()),
                   "entire original failed prefix was retained")
        actual = set()
        for path in self.root.rglob("*"):
            self.check(not path.is_symlink(), "no cached symbolic link")
            if path.is_file():
                actual.add(relative(path.relative_to(self.root).as_posix()))
        self.check(actual == set(self.rows), "cached file set exactly matches original stream proof")
        self.names = tuple(sorted(self.rows))
        self.scope = dict(original_archive_reopened=False,
                          compressed_archive_hash_inherited=True,
                          original_zip_crc_inherited_from_frozen_stream_proof=True,
                          cached_member_hashes_independently_rechecked=True,
                          proof_sha256=proof_sha256)

    def _stream(self, name):
        return (self.root / name).open("rb")

    def _expected(self, name):
        return self.rows[name]


class ZipEvidence(Evidence):
    """Original one-pass semantic/hash stream for a newly supplied artifact."""
    def __init__(self, path, expected):
        super().__init__()
        self.path = Path(path)
        self.check(file_identity(self.path) == {k: expected[k] for k in ("bytes", "sha256")},
                   "original compressed archive exact bytes and SHA256")
        self.archive = zipfile.ZipFile(self.path)
        self.rows = {}
        for info in self.archive.infolist():
            if info.is_dir():
                continue
            name = relative(info.filename)
            self.check(name not in self.rows, "unique original ZIP member: " + name)
            self.check(not info.flag_bits & 1, "unencrypted original member")
            mode = info.external_attr >> 16
            self.check(not stat.S_ISLNK(mode) and (stat.S_IFMT(mode) in (0, stat.S_IFREG)),
                       "ordinary ZIP member")
            self.rows[name] = info
        self.names = tuple(sorted(self.rows))
        self.scope = dict(original_archive_reopened=False,
                          compressed_archive_hash_independently_verified=True,
                          every_member_streamed_to_EOF_once=True,
                          zip_crc_checked_by_stream=True)

    def _stream(self, name):
        return self.archive.open(self.rows[name])

    def _expected(self, name):
        return {"bytes": self.rows[name].file_size}

    def close(self):
        self.archive.close()
