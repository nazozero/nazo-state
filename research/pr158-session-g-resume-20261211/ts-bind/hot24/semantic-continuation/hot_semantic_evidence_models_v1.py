#!/usr/bin/env python3
"""Focused new policy checks using synthetic metadata and a non-ZIP byte spy."""
import copy
from datetime import datetime, timezone
import hashlib
import io
import json
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import zlib

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from hot_semantic_evidence_v1 import SemanticContinuationEvidence, ORACLE_LOCAL
from hot_supplement_evidence_v1 import file_stat

PIN = "64649915a19012b29ebbff9c680602a7bd86c5042e816c925de3595e1552db2b"

def sha(value):
    return hashlib.sha256(value).hexdigest()


class ArchiveSpy:
    def __init__(self, bodies):
        self.opens, self.bodies = [], bodies
    def open(self, info):
        self.opens.append(info.filename)
        return io.BytesIO(self.bodies[info.filename])
    def close(self):
        pass


def fixture(directory):
    e = SemanticContinuationEvidence.__new__(SemanticContinuationEvidence)
    e.checks, e.phase, e.closed, e.ledger_events = 0, "pure-focused", False, 0
    e.ledger, e.ledger_path = io.StringIO(), directory / "new-accesses.jsonl"
    e.expected, e._cache, e._json, e.proofs = {}, {}, {}, {}
    e._virtual, e._local = {}, {}
    e._inherited_proof_uses, e.attempted = set(), set()
    e.member_failures, e._prefix_attempts, e._prefixes = {}, set(), {}
    e.new_zip_members = e.new_zip_bytes = e.local_semantic_members = e.derived_members = 0
    e.max_new_members, e.max_new_bytes = 10, 10000
    e.first_identity = dict(path="synthetic-first.json", bytes=1, sha256=sha(b"first"))
    e.prior_identity = dict(path="synthetic-prior.json", bytes=1, sha256=sha(b"prior"))
    e.prior_ledger_identity = dict(path="synthetic-prior-ledger.jsonl", bytes=1, sha256=sha(b"ledger"))
    e.oracle_diagnostic_identity = dict(path="synthetic-oracle.json", bytes=1, sha256=sha(b"oracle"))
    e.diagnostic_identity, e.inventory_identity = {}, {}
    e.path = directory / "archive-metadata-sentinel"
    e.path.write_bytes(b"not a ZIP; never opened as one")
    e.archive_stat = file_stat(e.path)
    artifact = dict(path=str(e.path), bytes=e.path.stat().st_size, sha256=sha(e.path.read_bytes()))
    e.first_report = dict(original_artifact=artifact, inventory={"inherited": True})
    command = {"exact_original_dictionary": True}
    serialized = (json.dumps(command, sort_keys=True, indent=2) + "\n").encode()
    names = ["builds/baseline/build/command.json"] + [f"synthetic/known-{i}/completion.json" for i in range(3471)]
    for name in names:
        e._virtual[name] = (copy.deepcopy(command), "/synthetic/" + name)
        e.expected[name] = dict(bytes=len(serialized), sha256=sha(serialized))
    body_names, prefixes = set(), []
    for i in range(7):
        name = "bodies/" + sha(f"inherited-body-{i}".encode())
        body_names.add(name)
        identity = dict(bytes=100 + i, sha256=name.split("/")[1])
        e.expected[name] = identity
        prefixes.append(dict(sequence=i + 1, event="body_prefix_complete", member=name,
            inherited_full_identity=identity, returned_prefix_bytes=4, first4_hex="7f454c46",
            full_body_sha_recomputed_now=False, original_member_EOF_now=False, original_CRC_checked_now=False))
    e.body_whitelist = body_names
    observed = []
    for cell in range(24):
        for phase in ("aa", "ab"):
            if phase == "ab" and cell in (15, 16, 17):
                continue
            for pair in range(6):
                for position in range(2):
                    role = "candidate" if position == pair % 2 else "control"
                    name = f"cells/{cell:02d}/{phase}/pair-{pair}-{position}-{role}"
                    row = dict(directory=name, complete=cell < 12)
                    if cell < 12:
                        row["functional"] = True
                    else:
                        row["error"] = "ValueError('standalone original baseline oracle required before distributed observations')"
                    observed.append(row)
    e.prior_supplement = dict(schema="session-g.ts-hot.unfinished-gates-supplement.v1",
        inherited_first_report={"sha256": e.first_identity["sha256"]}, source={"complete": True},
        observed_source_ELF_aliases=8, observed_unique_ELF_bodies=7,
        inherited_command_bindings=dict(commands=1736, bound_member_references=3472),
        supplemental_reads=dict(member_failures={}, ledger_path=e.prior_ledger_identity["path"], ledger_events=10,
            body_magic_newly_read=sorted(body_names), body_magic_attempts=sorted(body_names)),
        functional=dict(observations=observed, observed_complete=288, oracle=None, native_controls=[]))
    local, extracted, e.zip_rows, contents = {}, [], {}, {}
    for i, name in enumerate(sorted(ORACLE_LOCAL), 8):
        data = b"{}\n" if name.endswith(".json") else (name + " original synthetic bytes").encode()
        target = directory / Path(name).name
        target.write_bytes(data)
        identity = dict(bytes=len(data), sha256=sha(data))
        e.expected[name] = identity
        crc = zlib.crc32(data)
        e.zip_rows[name] = SimpleNamespace(filename=name, CRC=crc)
        local[name] = dict(sequence=i, event="semantic_read_complete", member=name, expected=identity,
            **identity, original_member_EOF_now=True, original_CRC_checked_now=True, full_sha_checked_now=True)
        extracted.append(dict(member=name, retained=str(target), **identity, original_CRC_checked_now=True,
            original_EOF_now=True, zip_crc32=crc, first_supplement_ledger_line=i))
    e.oracle_diagnostic = dict(complete=True, original_archive=artifact, data_reads=extracted)
    records = dict(prefixes=prefixes, oracle=local, count=10)
    access_names = ["cells/12/aa/pair-0-0-candidate/inputs/request.bin",
                    "cells/12/aa/pair-0-0-candidate/measurement/histogram.txt",
                    "cells/15/ab/pair-0-0-candidate/result.json",
                    "cells/00/aa/pair-0-0-candidate/result.json",
                    "builds/baseline/manifest.json", "untimed/native-baseline-2/result.json"]
    for name in access_names:
        data = b"synthetic allowed-or-forbidden body"
        contents[name] = data
        e.expected[name] = dict(bytes=len(data), sha256=sha(data))
        e.zip_rows[name] = SimpleNamespace(filename=name, CRC=zlib.crc32(data))
    e._cache["builds/baseline/manifest.json"] = contents["builds/baseline/manifest.json"]
    e._json["cells/00/aa/pair-0-0-candidate/result.json"] = {"already_cached": True}
    e.archive = ArchiveSpy(contents)
    e.names = tuple(sorted(e.expected))
    return e, records


def main():
    destination = HERE / "semantic-evidence-models-first.json"
    if destination.exists():
        raise SystemExit("first focused outcome exists; no automatic rerun")
    assert sha((HERE / "hot_semantic_evidence_v1.py").read_bytes()) == PIN
    report = dict(schema="session-g.ts-hot.semantic-evidence-focused.v1",
                  started_at=datetime.now(timezone.utc).isoformat(), cases=[], failures=[],
                  original_artifact_read=False, actual_constructor_run=False, product_run=False,
                  broad_or_closed_models_rerun=False, synthetic_archive_scope="in-memory spy only; no ZIP opened",
                  adapter_sha256=PIN)
    def need(value, message):
        if not value:
            raise AssertionError(message)
    with tempfile.TemporaryDirectory(prefix="g-semantic-evidence-focused-") as temporary:
        directory = Path(temporary)
        def case(name, action, error=None, mutate=None):
            e, records = fixture(directory)
            caught = None
            try:
                if mutate:
                    mutate(e, records)
                e._install_continuation(records)
                action(e)
            except Exception as ex:
                caught = ex
            passed = caught is None if error is None else isinstance(caught, ValueError) and error in str(caught)
            row = dict(name=name, passed=passed, expected_rejection=error is not None, archive_streams=len(e.archive.opens), guards=e.checks)
            if caught is not None:
                row["error"] = repr(caught)
            report["cases"].append(row)
            if not passed:
                report["failures"].append(row)
        def magic(e):
            for name in sorted(e.body_whitelist):
                need(e.body(name)["first4_hex"] == e._prior_magic[name]["first4_hex"], "magic comes from prior record")
            need(not e.archive.opens and not e._prefixes and not e._prefix_attempts, "no prefix stream/cache fabricated")
            r = e.report()
            need(r["body_magic_newly_read"] == [] and len(r["semantic_continuation"]["inherited_body_magic"]) == 7, "new and inherited magic separated")
        def command(e):
            def forbidden(_):
                raise AssertionError("command serialization must not run")
            e._derived_bytes = forbidden
            name = "builds/baseline/build/command.json"
            value = e.json(name); value["changed"] = True
            need("changed" not in e.json(name) and e.body(name) == e.expected[name], "deep copy and inherited index")
            need(not e.archive.opens and e.derived_members == 0, "no command byte read or rebinding")
        def local(e):
            for name in sorted(ORACLE_LOCAL):
                need(sha(e.read(name)) == e.expected[name]["sha256"], "original local cache used")
            need(not e.archive.opens and e.local_semantic_members == 3, "three local semantic reads only")
        def selected(e):
            name = "cells/12/aa/pair-0-0-candidate/inputs/request.bin"
            need(sha(e.read(name)) == e.expected[name]["sha256"] and e.archive.opens == [name], "one permitted semantic byte stream")
        case("seven_magic_values_inherited_without_read_and_reported_separately", magic)
        case("commands_return_bound_dictionary_without_serialization_or_rebinding", command)
        case("exact_three_oracle_local_bodies_used_without_archive_stream", local)
        case("present_unfinished_TS_member_retains_original_full_hash_gate", selected)
        case("cached_closed_KV_json_is_not_reopened", lambda e:e.json("cells/00/aa/pair-0-0-candidate/result.json"), "only unfinished")
        case("cached_source_manifest_is_not_reopened", lambda e:e.read("builds/baseline/manifest.json"), "only unfinished")
        case("full_ELF_bytes_cannot_be_read", lambda e:e.read(sorted(e.body_whitelist)[0]), "only unfinished")
        case("histogram_cannot_be_read_under_allowed_TS_root", lambda e:e.read("cells/12/aa/pair-0-0-candidate/measurement/histogram.txt"), "closed histograms")
        case("absent_AB_slot_cannot_gain_access_from_inventory_membership", lambda e:e.read("cells/15/ab/pair-0-0-candidate/result.json"), "only unfinished")
        case("undeclared_fifth_Native_control_cannot_be_read", lambda e:e.json("untimed/native-baseline-2/result.json"), "only unfinished")
        case("command_original_bytes_must_not_be_rebound", lambda e:e.read("builds/baseline/build/command.json"), "use inherited original command")
        case("missing_magic_ledger_record_rejected", lambda e:None, "every inherited body magic", lambda e,r:r["prefixes"].pop())
        case("wrong_magic_value_rejected", lambda e:None, "exact completed prior", lambda e,r:r["prefixes"][0].update(first4_hex="00000000"))
        case("wrong_magic_body_identity_rejected", lambda e:None, "exact completed prior", lambda e,r:r["prefixes"][0].update(inherited_full_identity={"bytes":1,"sha256":"0"*64}))
        case("oracle_cache_wrong_original_identity_rejected", lambda e:None, "local oracle identity", lambda e,r:e.oracle_diagnostic["data_reads"][0].update(sha256="0"*64))
        case("oracle_cache_missing_prior_semantic_proof_rejected", lambda e:None, "exact three original", lambda e,r:r["oracle"].pop(next(iter(r["oracle"]))))
        case("prior_KV_false_gate_cannot_be_inherited", lambda e:None, "closed KV semantic", lambda e,r:e.prior_supplement["functional"]["observations"][0].update(complete=False))
        case("prior_command_binding_count_must_be_complete", lambda e:None, "all original command members", lambda e,r:e.prior_supplement["inherited_command_bindings"].update(bound_member_references=3471))
    report.update(passed=not report["failures"], cases_total=len(report["cases"]),
                  expected_rejections=sum(x["expected_rejection"] for x in report["cases"]),
                  guard_calls=sum(x["guards"] for x in report["cases"]),
                  finished_at=datetime.now(timezone.utc).isoformat(), self_sha256=sha(Path(__file__).read_bytes()))
    body=(json.dumps(report,indent=2,sort_keys=True)+"\n").encode()
    with destination.open("xb") as f:f.write(body)
    print(json.dumps({"path":str(destination),"bytes":len(body),"sha256":sha(body),"passed":report["passed"],"cases":report["cases_total"],"guard_calls":report["guard_calls"]}))
    return 0 if report["passed"] else 1


if __name__=="__main__":
    raise SystemExit(main())
