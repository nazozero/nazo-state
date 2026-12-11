#!/usr/bin/env python3
"""Focused synthetic controls; never opens the original Hot24 ZIP or report."""
import argparse
import copy
import hashlib
import json
from pathlib import Path
import tempfile
import zipfile

from hot_supplement_evidence_v1 import SupplementalEvidence
from hot_gate_overlay_v1 import gate_overlay, numeric_projection, PROCESS_PATHS


def digest(body):
    return hashlib.sha256(body).hexdigest()


def original_json(value):
    return (json.dumps(value, sort_keys=True, indent=2, allow_nan=False) + "\n").encode()


def write_json(path, value):
    body = original_json(value)
    path.write_bytes(body)
    return dict(path=str(path), bytes=len(body), sha256=digest(body))


def fixture(root, *, damaged_member=False, alternate_command_spacing=False):
    root.mkdir()
    launch = dict(argv=["synthetic-only"], cwd="/synthetic", started_at="2026-12-11T00:00:00+00:00")
    completion = dict(launch, pid=1001, exit_code=0, ended_at="2026-12-11T00:00:01+00:00")
    folder = "commands/synthetic"
    command = original_json(launch)
    if alternate_command_spacing:
        command = json.dumps(launch, separators=(",", ":")).encode()
    members = {folder + "/command.json": command,
               folder + "/completion.json": original_json(completion),
               "fixture/source.json": b'{"source":1}\n',
               "fixture/response.bin": b"$3\r\nold\r\n",
               "fixture/histogram.txt": b"1 1\n"}
    bodies = []
    for index in range(7):
        body = b"\x7fELF" + bytes([index]) * 4
        name = "bodies/" + digest(body)
        members[name] = body
        bodies.append(name)
    inventory = dict(files=[dict(path=name, bytes=len(body), sha256=digest(body)) for name, body in sorted(members.items())])
    members["inventory.json"] = original_json(inventory)
    archive = root / "synthetic.zip"
    written = dict(members)
    if damaged_member:
        written["fixture/response.bin"] = b"$3\r\nbad\r\n"
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as z:
        for name, body in written.items():
            z.writestr(name, body)
    artifact = dict(path=str(archive), bytes=archive.stat().st_size,
                    sha256=digest(archive.read_bytes()), artifact_id=1, run=2, job=3, head_sha="synthetic")
    scope = dict(compressed_archive_hash_independently_verified=True,
                 every_member_streamed_to_EOF_once=True, zip_crc_checked_by_stream=True,
                 original_archive_reopened=False)
    inv_proof = dict(files=len(members) - 1, members=len(members), verified_members=len(members), scope=scope)
    first = dict(schema="session-g.ts-hot.independent-outer-audit.v1", inventory=inv_proof,
        member_proofs_completed=len(members), member_streams_attempted=len(members), original_member_count=len(members),
        member_failures={}, verification_errors=[dict(scope="source_or_build", error="ValueError('producer compiler view agrees with independent original argv parse')")],
        metrics=dict(no_arithmetic_verification_errors=True, verification_error_count=0, errors=[]),
        observed_counts=dict(actual_ELF_members=7), original_artifact=artifact,
        commands=dict(failures=[], orphan_starts=[], orphan_completions=[], original_commands={folder:
            dict(path=folder, started=True, finished=True, launch=launch, completion=completion)}))
    first_id = write_json(root / "first.json", first)
    extracted = []
    with zipfile.ZipFile(archive) as z:
        for name in ("inventory.json", "fixture/source.json"):
            retained = root / name.replace("/", "_")
            retained.write_bytes(members[name])
            info = z.getinfo(name)
            extracted.append(dict(member=name, retained=str(retained), bytes=len(members[name]),
                bytes_read=len(members[name]), sha256=digest(members[name]), EOF_CRC_checked=True, zip_crc32=info.CRC))
    diagnostic = dict(complete=True, archive_hash_inherited=True, full_members_rescanned=False,
        original_first_report=first_id, original_artifact=artifact, original_inventory_pass_inherited=inv_proof,
        data_read=extracted)
    diag_id = write_json(root / "diagnostic.json", diagnostic)
    return dict(first_report_path=root / "first.json", first_report_sha256=first_id["sha256"],
        diagnostic_path=root / "diagnostic.json", diagnostic_sha256=diag_id["sha256"],
        inventory_sha256=digest(members["inventory.json"]), ledger_path=root / "reads.jsonl"), bodies, launch


class ReadSpy:
    def __init__(self, stream, calls):
        self.stream, self.calls = stream, calls
    def __enter__(self):
        return self
    def __exit__(self, *args):
        self.stream.close()
    def read(self, size=-1):
        self.calls.append(size)
        return self.stream.read(size)


def metrics_fixture():
    cells, refs = [], {}
    for index in range(24):
        surface = "commands" if index < 6 else "tcp" if index < 12 else "tcp-two-nodes"
        cell = dict(surface=surface)
        stages = {}
        skip = index in (15, 16, 17)
        for phase in ("aa", "ab"):
            present = phase == "aa" or not skip
            rows = []
            for pair in range(6):
                for position, role in enumerate(("candidate", "control")):
                    label = "candidate" if role == "candidate" else "baseline"
                    directory = f"cells/{index:02d}/{phase}/pair-{pair}-{position}-{label}"
                    arm = "candidate" if phase == "ab" and role == "candidate" else "baseline"
                    sample, proofs = {}, {}
                    for number, (proc_role, suffix) in enumerate(PROCESS_PATHS[surface].items()):
                        pid = 10000 + index * 1000 + (100 if phase == "ab" else 0) + pair * 10 + position * 3 + number
                        body = ("a" if arm == "baseline" else "b") * 64
                        sample[proc_role] = dict(pid=pid, cpu_ns=12345,
                            executable=dict(prehashed_sha256=body, actual_stat=dict(size=100)))
                        proofs[proc_role] = dict(verified=True, pid=pid, sha256=body, bytes=100,
                            process_directory=directory + "/" + suffix,
                            completion_member=directory + "/" + suffix + "/completion.json", completion_sha256="c" * 64)
                    row = dict(directory=directory, actual_arm=arm, pair=pair, role=role, position=position,
                        present=present, row_present=present, metric_valid=present, sampling_valid=present,
                        before=dict(processes=sample), after=dict(processes=copy.deepcopy(sample)),
                        independent_functional_gate=None, source_gate=None, elf_identity=None,
                        metrics=dict(opaque_number=1.23456789), histogram=dict(count=1000))
                    rows.append(row)
                    if present:
                        refs[directory] = dict(source_arm=arm, independent_functional_gate=True, source_gate=True,
                            verified_process_elfs=proofs, elf_identity=dict(sha256=next(iter(proofs.values()))["sha256"]))
            computed = dict(outer_gates=None, independent_complete=False, sampling_complete=present,
                observation_files_complete=present, numeric_complete=present,
                numeric_aa_stable=(not skip) if phase == "aa" else None,
                unknown=dict(opaque=[] if present else [dict(pair=0, reason="missing_pair_member")]),
                medians=dict(opaque=1.2345 if present else None), ratios=dict(opaque=[1.0] * 6 if present else [None] * 6),
                adverse=dict(opaque=1.2345) if index in (2, 7) and phase == "ab" else {},
                conclusion="inherited_numeric_result" if present else "unresolved_numeric_or_sampling",
                same_elf_control_receipts=[dict(pair=pair, roles=dict(opaque="retained original identity view"), outer_identity_verified=False) for pair in range(6)])
            stages[phase] = dict(directory=f"cells/{index:02d}/{phase}", observations=rows,
                present=present, producer_complete_claim=present, recomputed=computed)
        cells.append(dict(index=index, cell=cell, stages=stages,
            aa_to_ab=dict(outer_aa_gate=None, status="pending", execution_authorized_by_metrics=False,
                         skip_record_present=skip, numeric_aa_stable=not skip, ab_present=not skip)))
    first = dict(no_arithmetic_verification_errors=True, verification_error_count=0, errors=[],
        cells=cells, counts=dict(declared_observation_slots=576, present_observations=540, skipped_ab_cells=3),
        negative_cells=[dict(cell=i, phase="ab", adverse=dict(opaque=1.2345)) for i in (2, 7)],
        unresolved_cells=[dict(cell=i, phase=p) for i in range(24) for p in ("aa", "ab")],
        adopt=False, product_accepted=False)
    return first, refs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    rows = []
    def case(name, action, rejected=False, pattern=None):
        row = dict(name=name, expected="reject" if rejected else "accept", passed=False)
        try:
            action()
            row.update(actual="accept", passed=not rejected)
        except ValueError as error:
            row.update(actual="reject", message=str(error), passed=rejected and (pattern is None or pattern in str(error)))
        except Exception as error:
            row.update(actual="unexpected_error", error=repr(error))
        rows.append(row)

    with tempfile.TemporaryDirectory(prefix="g-hot-supplement-pure-") as temp:
        root = Path(temp)
        counter = 0
        def evidence_case(action, *, changed=False, spacing=False, budget=None):
            nonlocal counter
            counter += 1
            kwargs, bodies, launch = fixture(root / str(counter), damaged_member=changed, alternate_command_spacing=spacing)
            if budget is not None:
                kwargs["max_new_bytes"] = budget
            e = SupplementalEvidence(**kwargs)
            try:
                action(e, bodies, launch)
            finally:
                e.close()

        def combined(e, bodies, launch):
            opened, calls = [], []
            original = e.archive.open
            def opening(info):
                opened.append(info.filename)
                return ReadSpy(original(info), calls)
            e.archive.open = opening
            assert e.json("commands/synthetic/command.json") == launch
            assert e.derived_members == 1 and opened == []
            assert e.json("fixture/source.json") == {"source": 1}
            assert e.local_semantic_members == 1 and opened == []
            one = e.body(bodies[0]); two = e.body(bodies[0])
            assert one == two and one["first4_hex"] == "7f454c46" and opened == [bodies[0]] and calls == [4]
            assert e.read("fixture/response.bin") == b"$3\r\nold\r\n"
            report = e.report()
            assert report["new_original_member_streams"] == 1 and report["new_original_member_bytes"] == 9
            assert report["body_magic_newly_read"] == [bodies[0]] and report["full_ELF_bodies_rehashed_now"] is False
        case("derived-command-local-cache-single-magic-semantic-read", lambda: evidence_case(combined))

        def spacing(e, bodies, launch):
            assert e.json("commands/synthetic/command.json") == launch
            assert e.derived_members == 0 and e.new_zip_members == 1
            events = [json.loads(line)["event"] for line in e.ledger_path.read_text().splitlines()]
            assert "derived_dictionary_needs_original_read" in events and "semantic_read_complete" in events
        case("unprovable-serialization-requires-exact-original-read", lambda: evidence_case(spacing, spacing=True))
        case("full-body-read-forbidden", lambda: evidence_case(lambda e,b,l:e.read(b[0])), True, "full body reads")
        case("closed-histogram-read-forbidden", lambda: evidence_case(lambda e,b,l:e.read("fixture/histogram.txt")), True, "histogram")
        case("global-inventory-pass-forbidden", lambda: evidence_case(lambda e,b,l:e.inventory()), True, "no new global")
        case("remaining-member-scan-forbidden", lambda: evidence_case(lambda e,b,l:e.verify_remaining()), True, "whole-member")
        case("body-prefix-closed-whitelist", lambda: evidence_case(lambda e,b,l:e.body("bodies/" + "d" * 64)), True, "identity exists")
        case("new-read-byte-budget-enforced", lambda: evidence_case(lambda e,b,l:e.read("fixture/response.bin"), budget=0), True, "budget")
        case("new-semantic-SHA-mismatch-is-not-inherited-success", lambda: evidence_case(lambda e,b,l:e.read("fixture/response.bin"), changed=True), True, "exactly match")
        def no_retry(e,b,l):
            try:
                e.read("fixture/response.bin")
            except ValueError:
                pass
            assert "fixture/response.bin" in e.member_failures
            e.read("fixture/response.bin")
        case("failed-member-cannot-be-retried", lambda: evidence_case(no_retry, changed=True), True, "one necessary")
        def no_binary_cache(e,b,l):
            e.read("fixture/response.bin")
            assert "fixture/response.bin" not in e._cache
            e.read("fixture/response.bin")
        case("binary-semantic-body-is-not-retained-or-reread", lambda: evidence_case(no_binary_cache), True, "one necessary")

    first, refs = metrics_fixture()
    original = copy.deepcopy(first)
    def complete():
        out = gate_overlay(first, refs, source_complete=True)
        view, receipt = out["metrics_for_schedule"], out["receipt"]
        assert first == original and numeric_projection(view) == numeric_projection(first)
        assert receipt["absent_AB_stages"] == [15, 16, 17]
        assert {(x["cell"],x["phase"]) for x in view["unresolved_cells"]} == {(15,"ab"),(16,"ab"),(17,"ab")}
        assert view["negative_cells"] == original["negative_cells"]
        assert all(x["aa_to_ab"]["execution_authorized_by_metrics"] is False for x in view["cells"])
    case("540-complete-gates-preserve-36-absent-and-all-numbers", complete)
    first_dir = next(iter(refs))
    def missing_ref():
        selected = copy.deepcopy(refs);del selected[first_dir]
        out = gate_overlay(first, selected, source_complete=True)["metrics_for_schedule"]
        assert len(out["unresolved_cells"]) == 4
        assert out["cells"][0]["stages"]["aa"]["recomputed"]["same_elf_control_receipts"][0]["outer_identity_verified"] is False
    case("missing-new-proof-stays-unknown", missing_ref)
    def missing_role():
        selected = copy.deepcopy(refs)
        target = next(d for d in selected if d.startswith("cells/12/aa/"))
        del selected[target]["verified_process_elfs"]["peer"]
        out = gate_overlay(first, selected, source_complete=True)
        patch = next(x for x in out["receipt"]["observation_gate_patches"] if x["directory"] == target)
        assert patch["source_gate"] is None and patch["unknown"] == "missing_complete_actual_process_ELF_roster"
    case("same-client-alone-cannot-promote-all-process-source", missing_role)
    case("unfinished-global-source-cannot-promote-stage", lambda:gate_overlay(first, refs, source_complete=False), True, "unfinished global source")
    def mutate_ref(field, value):
        selected = copy.deepcopy(refs)
        role = next(iter(selected[first_dir]["verified_process_elfs"]))
        selected[first_dir]["verified_process_elfs"][role][field] = value
        return gate_overlay(first, selected, source_complete=True)
    case("wrong-actual-PID-rejected", lambda:mutate_ref("pid",1), True, "measured PID")
    case("wrong-actual-ELF-rejected", lambda:mutate_ref("sha256","d"*64), True, "ELF identity")
    case("wrong-actual-size-rejected", lambda:mutate_ref("bytes",101), True, "ELF size")
    case("wrong-completion-member-scope-rejected", lambda:mutate_ref("completion_member","other/completion.json"), True, "exact observation role")
    def absent_success():
        selected = copy.deepcopy(refs)
        missing = first["cells"][15]["stages"]["ab"]["observations"][0]["directory"]
        selected[missing] = dict(independent_functional_gate=True, source_gate=True)
        return gate_overlay(first, selected, source_complete=True)
    case("unexecuted-AB-cannot-acquire-proof", absent_success, True, "unexecuted")
    def undeclared():
        selected = copy.deepcopy(refs);selected["cells/99/aa/extra"] = {}
        return gate_overlay(first, selected, source_complete=True)
    case("undeclared-proof-reference-rejected", undeclared, True, "undeclared")
    report = dict(schema="session-g.ts-hot.supplement-component-models.v1", pure_synthetic=True,
        real_original_artifact_read=False, prior_metrics_recomputed=False, product_executed=False,
        models=rows, model_count=len(rows), passed=all(x["passed"] for x in rows),
        failures=[x["name"] for x in rows if not x["passed"]],
        components={name:dict(bytes=(Path(__file__).parent/name).stat().st_size,
                     sha256=digest((Path(__file__).parent/name).read_bytes()))
                    for name in ("hot_supplement_evidence_v1.py","hot_gate_overlay_v1.py","hot_supplement_models_v1.py")})
    with args.output.open("x") as stream:
        json.dump(report,stream,sort_keys=True,indent=2);stream.write("\n")
    raw=args.output.read_bytes()
    print(json.dumps(dict(path=str(args.output),bytes=len(raw),sha256=digest(raw),
                         passed=report["passed"],models=len(rows),failures=report["failures"])))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
