"""Necessary semantic reads after the anchored, completed Hot24 inventory pass.

Full archive/member hashes belong to the first immutable report. This adapter
does not repeat that pass. Newly needed semantic bytes are still checked against
the restored original inventory. The seven body hashes are inherited; only their
four-byte magic is read now. Every mode of evidence use has a separate ledger.
"""
import copy
import datetime as dt
import hashlib
import json
from pathlib import Path
import re
import stat
import zipfile

from hot_evidence_v1 import decode_json, need, relative, sha

MAX_MEMBER = 32 * 1024 * 1024
MAX_METADATA = 64 * 1024 * 1024
BODY_COUNT = 7
HEX = re.compile(r"[0-9a-f]{64}\Z")
TEXT_SUFFIXES = (".json", ".txt", ".log", ".py", ".rs", ".md", ".lua", ".yml")


def stamp():
    return dt.datetime.now(dt.timezone.utc).isoformat()


def file_stat(path):
    value = path.stat()
    return dict(device=value.st_dev, inode=value.st_ino, bytes=value.st_size,
                mtime_ns=value.st_mtime_ns, ctime_ns=value.st_ctime_ns)


def pinned_file(path, expected):
    path = Path(path)
    need(path.is_file() and path.stat().st_size <= MAX_METADATA, "bounded pinned metadata file")
    body = path.read_bytes()
    need(HEX.fullmatch(expected) is not None and sha(body) == expected, "exact pinned metadata SHA: " + str(path))
    return body, dict(path=str(path), bytes=len(body), sha256=expected)


class SupplementalEvidence:
    def __init__(self, *, first_report_path, first_report_sha256,
                 diagnostic_path, diagnostic_sha256, inventory_sha256,
                 ledger_path, archive_path=None, max_new_members=None,
                 max_new_bytes=None):
        self.checks = 0
        self.phase = "initialization"
        self.closed = False
        self.archive = None
        self.ledger_path = Path(ledger_path)
        self.ledger_path.parent.mkdir(parents=True, exist_ok=True)
        self.ledger = self.ledger_path.open("x")
        self.ledger_events = 0
        self._cache, self._json, self.proofs = {}, {}, {}
        self._virtual, self._local = {}, {}
        self._inherited_proof_uses = set()
        self.attempted, self.member_failures = set(), {}
        self._prefix_attempts, self._prefixes = set(), {}
        self.new_zip_members = self.new_zip_bytes = self.local_semantic_members = 0
        self.derived_members = 0
        try:
            raw, self.first_identity = pinned_file(first_report_path, first_report_sha256)
            self.first_report = decode_json(raw)
            raw, self.diagnostic_identity = pinned_file(diagnostic_path, diagnostic_sha256)
            self.diagnostic = decode_json(raw)
            first, diag = self.first_report, self.diagnostic
            self.check(first["schema"] == "session-g.ts-hot.independent-outer-audit.v1",
                       "anchored original independent report schema")
            inv = first["inventory"]
            self.check(inv["members"] == inv["verified_members"] == first["member_proofs_completed"]
                       == first["member_streams_attempted"] == first["original_member_count"]
                       and not first["member_failures"], "first complete original membership proof, without failed streams")
            for key in ("compressed_archive_hash_independently_verified", "every_member_streamed_to_EOF_once", "zip_crc_checked_by_stream"):
                self.check(inv["scope"].get(key) is True, "first inherited full-byte/CRC proof: " + key)
            self.check(first["verification_errors"] == [dict(scope="source_or_build", error="ValueError('producer compiler view agrees with independent original argv parse')")],
                       "only the explicit first source-view representation failure is eligible")
            self.check(first["metrics"]["no_arithmetic_verification_errors"] is True
                       and first["metrics"]["verification_error_count"] == 0
                       and not first["metrics"]["errors"], "first numerical evidence is complete and unchanged")
            self.check(diag["complete"] is True and diag["archive_hash_inherited"] is True
                       and diag["full_members_rescanned"] is False,
                       "bounded original diagnostic extraction, not an invented full cache")
            self.check(diag["original_first_report"] == self.first_identity
                       and diag["original_artifact"] == first["original_artifact"]
                       and diag["original_inventory_pass_inherited"] == inv,
                       "diagnostic is bound to this first report/archive/inventory proof")
            extracted = diag["data_read"]
            self.check(isinstance(extracted, list) and len({x["member"] for x in extracted}) == len(extracted),
                       "unique original diagnostic member extractions")
            entries = [x for x in extracted if x["member"] == "inventory.json"]
            self.check(len(entries) == 1, "one restored original inventory")
            inventory_entry = entries[0]
            self.check(inventory_entry["EOF_CRC_checked"] is True
                       and inventory_entry["sha256"] == inventory_sha256,
                       "original inventory extraction has a pinned full stream proof")
            inventory_body, self.inventory_identity = pinned_file(inventory_entry["retained"], inventory_sha256)
            self.check(len(inventory_body) == inventory_entry["bytes"] == inventory_entry["bytes_read"],
                       "complete restored original inventory bytes")
            self.original_inventory = decode_json(inventory_body)
            rows = self.original_inventory["files"]
            self.expected = {}
            for row in rows:
                name = relative(row["path"])
                self.check(name != "inventory.json" and name not in self.expected
                           and type(row["bytes"]) is int and row["bytes"] >= 0
                           and isinstance(row["sha256"], str) and HEX.fullmatch(row["sha256"]) is not None,
                           "unique bounded original inventory identity")
                self.expected[name] = {k: row[k] for k in ("bytes", "sha256")}
            self.check(len(rows) == inv["files"] and len(rows) + 1 == inv["members"],
                       "restored original inventory exactly matches inherited cardinality")
            self.expected["inventory.json"] = {k: self.inventory_identity[k] for k in ("bytes", "sha256")}
            self.names = tuple(sorted(self.expected))
            self.body_whitelist = {name for name in self.names if name.startswith("bodies/")}
            self.check(len(self.body_whitelist) == BODY_COUNT == first["observed_counts"]["actual_ELF_members"],
                       "closed seven-body namespace from the original inventory")
            for name in self.body_whitelist:
                expected = self.expected[name]
                self.check(HEX.fullmatch(name[len("bodies/"):]) is not None
                           and name == "bodies/" + expected["sha256"] and expected["bytes"] >= 4,
                           "each sealed body name is its inherited complete SHA")
            self._cache["inventory.json"] = inventory_body
            self._json["inventory.json"] = self.original_inventory
            for row in extracted:
                name = relative(row["member"])
                self.check(name in self.expected and row["EOF_CRC_checked"] is True
                           and {k: row[k] for k in ("bytes", "sha256")} == self.expected[name]
                           and row["bytes_read"] == row["bytes"], "diagnostic cached member exactly matches original inventory")
                self._local[name] = row
            self._prepare_commands()
            self.path = Path(archive_path or first["original_artifact"]["path"])
            self.check(str(self.path) == first["original_artifact"]["path"], "same original archive path; no substituted archive")
            self.archive_stat = file_stat(self.path)
            self.check(self.archive_stat["bytes"] == first["original_artifact"]["bytes"], "original archive size unchanged")
            self.archive = zipfile.ZipFile(self.path)
            self.zip_rows = {}
            for info in self.archive.infolist():
                if info.is_dir():
                    continue
                name = relative(info.filename)
                mode = info.external_attr >> 16
                self.check(name not in self.zip_rows and name in self.expected
                           and not info.flag_bits & 1 and not stat.S_ISLNK(mode)
                           and stat.S_IFMT(mode) in (0, stat.S_IFREG)
                           and info.file_size == self.expected[name]["bytes"],
                           "unchanged ordinary original ZIP metadata namespace and size")
                self.zip_rows[name] = info
            self.check(set(self.zip_rows) == set(self.names), "exact sealed original ZIP membership metadata")
            for name, row in self._local.items():
                self.check(self.zip_rows[name].CRC == row["zip_crc32"], "restored diagnostic CRC metadata matches this archive")
            semantic_names = set(self.names) - self.body_whitelist - {"inventory.json"}
            ceiling_bytes = sum(self.expected[x]["bytes"] for x in semantic_names)
            self.max_new_members = len(semantic_names) if max_new_members is None else max_new_members
            self.max_new_bytes = ceiling_bytes if max_new_bytes is None else max_new_bytes
            self.check(type(self.max_new_members) is int and 0 <= self.max_new_members <= len(semantic_names)
                       and type(self.max_new_bytes) is int and 0 <= self.max_new_bytes <= ceiling_bytes,
                       "new-read limits cannot exceed the closed non-body original inventory")
            self._record("initialization", first_report=self.first_identity, diagnostic=self.diagnostic_identity,
                         inventory=self.inventory_identity, original_artifact=first["original_artifact"],
                         inherited_original_members=inv["members"], body_whitelist=sorted(self.body_whitelist),
                         max_member_bytes=MAX_MEMBER, max_new_members=self.max_new_members,
                         max_new_bytes=self.max_new_bytes, archive_sha_recomputed_now=False,
                         archive_integrity_scope="full SHA/CRC inherited from the first pinned report; current ZIP namespace/size and during-use stat checked")
        except Exception as error:
            self._record("initialization_failed", error=repr(error))
            if self.archive is not None:
                self.archive.close()
            self.ledger.close()
            self.closed = True
            raise

    def check(self, value, message):
        self.checks += 1
        need(value, message)

    def _record(self, event, **data):
        self.ledger_events += 1
        value = dict(sequence=self.ledger_events, at_utc=stamp(), phase=self.phase, event=event, **data)
        self.ledger.write(json.dumps(value, sort_keys=True, allow_nan=False) + "\n")
        self.ledger.flush()

    def _prepare_commands(self):
        commands = self.first_report["commands"]
        self.check(not commands["failures"] and not commands["orphan_starts"] and not commands["orphan_completions"],
                   "first exact command union has no unverified member")
        for folder, row in commands["original_commands"].items():
            self.check(relative(folder) == row["path"] and row["started"] is True and row["finished"] is True,
                       "inherited original command has its precise member folder")
            for suffix, key in (("command.json", "launch"), ("completion.json", "completion")):
                name = folder + "/" + suffix
                self.check(name in self.expected and isinstance(row[key], dict), "full inherited original command dictionary")
                self._virtual[name] = (row[key], "/commands/original_commands/" + folder + "/" + key)

    def _derived_bytes(self, name):
        if name not in self._virtual:
            return None
        value, pointer = self._virtual[name]
        # Exact frozen common.write format. These are derived verification
        # bytes, never a claim of a second original archive stream.
        body = (json.dumps(value, sort_keys=True, indent=2, allow_nan=False) + "\n").encode()
        expected = self.expected[name]
        if len(body) != expected["bytes"] or sha(body) != expected["sha256"]:
            self._record("derived_dictionary_needs_original_read", member=name, expected=expected,
                         first_report_pointer=pointer, reason="exact original serialization identity unavailable")
            return None
        self.derived_members += 1
        self._record("derived_json_identity_verified", member=name, expected=expected,
                     first_report_sha256=self.first_identity["sha256"], first_report_pointer=pointer,
                     original_bytes_streamed_now=False, original_format="sort_keys/indent2/allow_nan=False/newline")
        self._cache[name] = body
        return body

    def read(self, name):
        name = relative(name)
        self.check(name in self.expected, "requested original semantic member exists: " + name)
        self.check(name not in self.body_whitelist, "full body reads are forbidden in this supplement")
        self.check(not name.endswith("/histogram.txt"), "closed histogram arithmetic is not reread")
        if name in self._cache:
            return self._cache[name]
        derived = self._derived_bytes(name)
        if derived is not None:
            return derived
        self.check(name not in self.attempted, "one necessary semantic read, including failed attempts")
        expected = self.expected[name]
        self.check(expected["bytes"] <= MAX_MEMBER, "bounded original semantic member")
        local = self._local.get(name)
        if local is None:
            self.check(self.new_zip_members + 1 <= self.max_new_members
                       and self.new_zip_bytes + expected["bytes"] <= self.max_new_bytes,
                       "bounded supplemental member/byte budget")
        self.attempted.add(name)
        origin = "previous_diagnostic_local_bytes" if local else "new_original_member_stream"
        self._record("semantic_read_started", member=name, expected=expected, origin=origin)
        digest, size, blocks = hashlib.sha256(), 0, []
        if local is None:
            self.new_zip_members += 1
        try:
            stream = Path(local["retained"]).open("rb") if local else self.archive.open(self.zip_rows[name])
            with stream:
                while chunk := stream.read(1024 * 1024):
                    size += len(chunk)
                    if local is None:
                        self.new_zip_bytes += len(chunk)
                    self.check(size <= expected["bytes"] and size <= MAX_MEMBER, "actual semantic stream stays within declared size")
                    digest.update(chunk)
                    blocks.append(chunk)
            self.check(size == expected["bytes"] and digest.hexdigest() == expected["sha256"],
                       "new semantic bytes exactly match original inventory")
            body = b"".join(blocks)
            if name in self._virtual:
                self.check(decode_json(body) == self._virtual[name][0], "necessary original bytes equal the first report's complete command dictionary")
            self.proofs[name] = dict(bytes=size, sha256=digest.hexdigest(), first4_hex=body[:4].hex())
            if name.endswith(TEXT_SUFFIXES):
                self._cache[name] = body
            if local is not None:
                self.local_semantic_members += 1
            self._record("semantic_read_complete", member=name, expected=expected, origin=origin,
                         original_member_EOF_now=local is None, original_CRC_checked_now=local is None,
                         full_sha_checked_now=True, bytes=size, sha256=digest.hexdigest())
            return body
        except Exception as error:
            self.member_failures[name] = dict(error=repr(error), origin=origin, streamed_prefix_bytes=size,
                                              streamed_prefix_sha256=digest.hexdigest(), complete=False)
            self._record("semantic_read_failed", member=name, expected=expected, **self.member_failures[name])
            raise

    def json(self, name):
        if name not in self._json:
            self._json[name] = decode_json(self.read(name))
        return copy.deepcopy(self._json[name])

    def body(self, name):
        name = relative(name)
        self.check(name in self.expected, "inherited original member identity exists")
        expected = dict(self.expected[name])
        if name in self.body_whitelist:
            if name not in self._prefixes:
                self.check(name not in self._prefix_attempts, "one four-byte body prefix attempt, no retry")
                self._prefix_attempts.add(name)
                self._record("body_prefix_started", member=name, inherited_full_identity=expected,
                             requested_returned_prefix_bytes=4)
                try:
                    with self.archive.open(self.zip_rows[name]) as stream:
                        prefix = stream.read(4)
                    self.check(len(prefix) == 4, "four actual body magic bytes available")
                    self._prefixes[name] = prefix.hex()
                    self._record("body_prefix_complete", member=name, first4_hex=prefix.hex(),
                                 returned_prefix_bytes=4, full_body_sha_recomputed_now=False,
                                 original_member_EOF_now=False, original_CRC_checked_now=False,
                                 inherited_full_identity=expected,
                                 io_scope="four returned uncompressed bytes; ZIP internals may read compressed buffering")
                except Exception as error:
                    self.member_failures[name] = dict(error=repr(error), complete=False, scope="four-byte prefix only")
                    self._record("body_prefix_failed", member=name, **self.member_failures[name])
                    raise
            return dict(expected, first4_hex=self._prefixes[name])
        if name not in self._inherited_proof_uses:
            self._inherited_proof_uses.add(name)
            self._record("member_identity_inherited", member=name, expected=expected,
                         first_report_sha256=self.first_identity["sha256"], new_original_bytes_read=False)
        if name in self.proofs:
            expected["first4_hex"] = self.proofs[name]["first4_hex"]
        return expected

    def verify_remaining(self):
        raise ValueError("supplement cannot repeat the closed whole-member scan")

    def inventory(self):
        raise ValueError("supplement inherits the pinned first inventory; no new global inventory pass")

    def report(self):
        if not self.closed:
            self.check(file_stat(self.path) == self.archive_stat, "original archive unchanged during necessary supplemental reads")
        return dict(schema="session-g.ts-hot.supplemental-evidence.v1", first_report=self.first_identity,
                    diagnostic=self.diagnostic_identity, original_inventory=self.inventory_identity,
                    inherited_full_inventory=self.first_report["inventory"],
                    inherited_full_body_hashes={name: self.expected[name] for name in sorted(self.body_whitelist)},
                    body_magic_newly_read=sorted(self._prefixes), body_magic_attempts=sorted(self._prefix_attempts),
                    new_original_member_streams=self.new_zip_members, new_original_member_bytes=self.new_zip_bytes,
                    diagnostic_local_semantic_reads=self.local_semantic_members,
                    exact_derived_command_members=self.derived_members,
                    new_semantic_full_proofs=len(self.proofs), member_failures=copy.deepcopy(self.member_failures),
                    ledger_path=str(self.ledger_path), ledger_events=self.ledger_events,
                    max_new_members=self.max_new_members, max_new_bytes=self.max_new_bytes, checks=self.checks,
                    archive_sha_recomputed_now=False, whole_members_rescanned=False,
                    full_ELF_bodies_rehashed_now=False, closed_histograms_reread=False)

    def close(self):
        if self.closed:
            return
        try:
            self.check(file_stat(self.path) == self.archive_stat, "original archive unchanged through supplement close")
            self._record("closed", new_original_member_streams=self.new_zip_members,
                         new_original_member_bytes=self.new_zip_bytes, failures=len(self.member_failures))
        finally:
            self.archive.close()
            self.ledger.close()
            self.closed = True
