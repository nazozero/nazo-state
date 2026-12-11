"""Thin unfinished-semantic access policy over the frozen supplemental reader.

Only original bytes still needed by oracle/Native/TS gates may stream. Closed
source, body hashes, magic, command identity and KV semantics are inherited.
"""
import copy
import json
import re

from hot_evidence_v1 import decode_json, relative
from hot_supplement_evidence_v1 import SupplementalEvidence, pinned_file

ORACLE_LOCAL = frozenset(
    "untimed/oracle/snapshots/verify-samples-helper" + suffix
    for suffix in (".capture.json", ".request.bin", ".response.bin")
)
UNTIMED_ROOTS = ("untimed/oracle",) + tuple(
    "untimed/native-" + arm + "-" + str(index)
    for arm in ("baseline", "candidate") for index in (0, 1)
)
OBSERVATION = re.compile(r"cells/(0[0-9]|1[0-9]|2[0-3])/(aa|ab)/pair-[0-5]-[01]-(candidate|control)\Z")
COMMAND_SUFFIXES = ("/command.json", "/completion.json")


class SemanticContinuationEvidence(SupplementalEvidence):
    def __init__(self, *, prior_supplement_path, prior_supplement_sha256,
                 prior_ledger_path, prior_ledger_sha256,
                 oracle_diagnostic_path, oracle_diagnostic_sha256, **base_parameters):
        super().__init__(**base_parameters)
        try:
            raw, self.prior_identity = pinned_file(prior_supplement_path, prior_supplement_sha256)
            self.prior_supplement = decode_json(raw)
            raw, self.prior_ledger_identity = pinned_file(prior_ledger_path, prior_ledger_sha256)
            ledger_records = self._ledger_selection(raw)
            raw, self.oracle_diagnostic_identity = pinned_file(oracle_diagnostic_path, oracle_diagnostic_sha256)
            self.oracle_diagnostic = decode_json(raw)
            self._install_continuation(ledger_records)
        except Exception as error:
            self._record("continuation_initialization_failed", error=repr(error))
            self.close()
            raise

    def _ledger_selection(self, raw):
        prefixes, local, count = [], {}, 0
        for count, line in enumerate(raw.splitlines(), 1):
            row = json.loads(line)
            self.check(row["sequence"] == count, "original prior ledger exact sequence")
            if row.get("event") == "body_prefix_complete":
                prefixes.append(row)
            if row.get("event") == "semantic_read_complete" and row.get("member") in ORACLE_LOCAL:
                self.check(row["member"] not in local, "one prior semantic proof per oracle member")
                local[row["member"]] = row
        return dict(prefixes=prefixes, oracle=local, count=count)

    def _install_continuation(self, records):
        prior, diagnostic = self.prior_supplement, self.oracle_diagnostic
        self.check(prior["schema"] == "session-g.ts-hot.unfinished-gates-supplement.v1"
                   and prior["inherited_first_report"]["sha256"] == self.first_identity["sha256"],
                   "exact prior supplement inherits this original first report")
        self.check(prior["source"]["complete"] is True
                   and prior["observed_source_ELF_aliases"] == 8
                   and prior["observed_unique_ELF_bodies"] == 7,
                   "prior source and all actual ELF aliases already verified")
        self.check(prior["inherited_command_bindings"]["commands"] == 1736
                   and prior["inherited_command_bindings"]["bound_member_references"] == 3472
                   and len(self._virtual) == 3472,
                   "all original command members were already identity bound")
        old_reads = prior["supplemental_reads"]
        self.check(not old_reads["member_failures"]
                   and old_reads["ledger_path"] == self.prior_ledger_identity["path"]
                   and old_reads["ledger_events"] == records["count"],
                   "exact prior complete access ledger without member failures")
        self.check(set(old_reads["body_magic_newly_read"]) == self.body_whitelist
                   and set(old_reads["body_magic_attempts"]) == self.body_whitelist,
                   "prior seven magic attempts and completed values are closed")
        self._prior_magic = {}
        for row in records["prefixes"]:
            name = relative(row["member"])
            self.check(name in self.body_whitelist and name not in self._prior_magic
                       and row["inherited_full_identity"] == self.expected[name]
                       and row["returned_prefix_bytes"] == 4
                       and row["first4_hex"] == "7f454c46"
                       and row["full_body_sha_recomputed_now"] is False
                       and row["original_member_EOF_now"] is False
                       and row["original_CRC_checked_now"] is False,
                       "exact completed prior four-byte magic evidence")
            self._prior_magic[name] = copy.deepcopy(row)
        self.check(set(self._prior_magic) == self.body_whitelist,
                   "every inherited body magic has its own actual ledger record")

        observed = prior["functional"]["observations"]
        roots, kv = set(), set()
        self.check(len(observed) == 540 and prior["functional"]["observed_complete"] == 288,
                   "prior observed semantic split is exactly 288 KV and 252 unfinished TS")
        for row in observed:
            name = relative(row["directory"])
            match = OBSERVATION.fullmatch(name)
            self.check(match is not None and name not in roots and name not in kv,
                       "prior observed directory is unique exact frozen slot")
            if int(match[1]) < 12:
                self.check(row["complete"] is True and row["functional"] is True,
                           "closed KV semantic result is actually complete")
                kv.add(name)
            else:
                self.check(row["complete"] is False and row["error"] ==
                           "ValueError('standalone original baseline oracle required before distributed observations')",
                           "only original unfinished TS dependency slots may be read")
                roots.add(name)
        self.check(len(kv) == 288 and len(roots) == 252
                   and prior["functional"]["oracle"] is None
                   and prior["functional"]["native_controls"] == [],
                   "old oracle/Native failure boundary is retained")
        self._semantic_roots = frozenset(roots)
        self._closed_kv_roots = frozenset(kv)
        self._inherited_command_uses, self._inherited_magic_uses = set(), set()

        archive = self.first_report["original_artifact"]
        self.check(diagnostic["complete"] is True
                   and {k: diagnostic["original_archive"][k] for k in ("path", "bytes", "sha256")}
                   == {k: archive[k] for k in ("path", "bytes", "sha256")},
                   "oracle local cache belongs to this original archive")
        extracted = diagnostic["data_reads"]
        self.check(len(extracted) == 3 and {x["member"] for x in extracted} == ORACLE_LOCAL
                   and set(records["oracle"]) == ORACLE_LOCAL,
                   "exact three original oracle diagnostic bodies only")
        for row in extracted:
            name = relative(row["member"])
            old = records["oracle"][name]
            expected = self.expected[name]
            self.check({k: row[k] for k in ("bytes", "sha256")} == expected
                       and row["original_CRC_checked_now"] is True
                       and row["original_EOF_now"] is True
                       and row["zip_crc32"] == self.zip_rows[name].CRC
                       and old["sequence"] == row["first_supplement_ledger_line"]
                       and old["expected"] == expected
                       and {k: old[k] for k in ("bytes", "sha256")} == expected
                       and old["original_member_EOF_now"] is True
                       and old["original_CRC_checked_now"] is True
                       and old["full_sha_checked_now"] is True,
                       "local oracle identity has original inventory and exact prior ledger support")
            self._local[name] = copy.deepcopy(row)
        self._record("semantic_continuation_ready", prior_supplement=self.prior_identity,
                     prior_ledger=self.prior_ledger_identity, oracle_diagnostic=self.oracle_diagnostic_identity,
                     inherited_command_members=3472, inherited_body_magic=7,
                     closed_KV_observations=288, unfinished_TS_observations=252,
                     oracle_local_members=sorted(ORACLE_LOCAL), original_command_identity_recomputed=False)

    def _semantic_access(self, name):
        self.check(name in self.expected, "requested continuation member is in original inventory")
        self.check(not name.endswith("/histogram.txt"), "closed histograms cannot be read in semantic continuation")
        self.check(not name.endswith(COMMAND_SUFFIXES), "use inherited original command dictionaries, never reread their bytes")
        allowed = name == "untimed/result.json" or any(
            name.startswith(root + "/") for root in UNTIMED_ROOTS + tuple(self._semantic_roots))
        self.check(allowed, "only unfinished oracle/Native/present-TS semantic members may be read")

    def read(self, name):
        name = relative(name)
        self._semantic_access(name)
        return super().read(name)

    def json(self, name):
        name = relative(name)
        if name in self._virtual:
            if name not in self._inherited_command_uses:
                self._inherited_command_uses.add(name)
                self._record("prior_bound_command_dictionary_inherited", member=name,
                             expected=self.expected[name], prior_supplement=self.prior_identity,
                             first_report_pointer=self._virtual[name][1],
                             original_bytes_read_now=False, identity_recomputed_now=False)
            return copy.deepcopy(self._virtual[name][0])
        self._semantic_access(name)
        return super().json(name)

    def body(self, name):
        name = relative(name)
        self.check(name in self.expected, "requested continuation identity exists")
        if name in self.body_whitelist:
            row = self._prior_magic[name]
            if name not in self._inherited_magic_uses:
                self._inherited_magic_uses.add(name)
                self._record("prior_body_magic_inherited", member=name, expected=self.expected[name],
                             first4_hex=row["first4_hex"], prior_ledger=self.prior_ledger_identity,
                             prior_sequence=row["sequence"], original_bytes_read_now=False)
            return dict(self.expected[name], first4_hex=row["first4_hex"])
        if name not in self._virtual:
            self._semantic_access(name)
        return super().body(name)

    def report(self):
        result = super().report()
        result["semantic_continuation"] = dict(
            prior_supplement=self.prior_identity, prior_ledger=self.prior_ledger_identity,
            oracle_diagnostic=self.oracle_diagnostic_identity,
            inherited_body_magic={name: {"first4_hex": row["first4_hex"], "prior_sequence": row["sequence"]}
                                  for name, row in sorted(self._prior_magic.items())},
            inherited_magic_metadata_uses=len(self._inherited_magic_uses),
            inherited_command_dictionary_uses=len(self._inherited_command_uses),
            command_identity_recomputed=False, allowed_TS_observation_roots=252,
            closed_KV_semantics_reread=False, local_oracle_members=sorted(ORACLE_LOCAL),
            byte_read_scope="only unfinished semantics; all actual streams remain SHA/size/EOF verified by frozen base")
        return result
