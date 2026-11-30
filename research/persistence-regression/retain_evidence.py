#!/usr/bin/env python3
"""Retain all formal aggregates and diagnostic tails in a plain gzip JSONL file.

Never changes input evidence. Only joint diagnostic vectors are reduced; every
run and every other field is retained. No custom compression or numeric encoding.
"""
from __future__ import annotations

import argparse
from collections import Counter
import copy
import gzip
import hashlib
import io
import json
import math
from pathlib import Path
import zipfile

import analyze


HERE = Path(__file__).resolve().parent
SOURCE = "835a35653b9030727714eb058f1da8a579257e26"
RUN = "https://github.com/nazozero/nazo-state/actions/runs/"
ARCHIVES = {
    "main.zip": (15336989761, 46328869692,
                 "2a70dd0d132d07f663deb42eb26bb5a64e003afd500507dc675d341acded29cd",
                 "2026-12-07T00:43:18Z", ""),
    "ablation.zip": (15337627797, 46328869692,
                     "eff1d4f6beddc2ee108227944759ffb0c0f0063ca21a917cb91f663a53726271",
                     "2026-12-07T00:40:34Z", ""),
    "controls.zip": (15337241061, 46328869692,
                     "0ffd1f049a6e52c39ef1d708f0f521c3f82c3ae111c66bb08f40df4eb5b0c8fe",
                     "2026-12-07T00:27:05Z", "controls/"),
    "syscalls.zip": (15337273372, 46329831353,
                     "ba8ffc5502ce40d23af6508f420500e0aa749812d86d7177e0898c61b2fe5f1c",
                     "2026-12-07T00:36:28Z", "syscalls/"),
}
EXPECTED = {"regression-main": 90, "regression-ablation": 40,
            "regression-diagnostic": 10, "regression-lifecycle": 12}
LOCAL = ("local-allocation", "local-analysis", "local-diagnostic", "local-smoke",
         "local-faults.json", "local-tests.txt", "local-syscalls/failure.json", "preflight")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def compact(value):
    return json.dumps(value, separators=(",", ":"), ensure_ascii=True).encode()


def checked_path(name):
    path = Path(name)
    assert not path.is_absolute() and ".." not in path.parts and path.parts, name
    return path


def reduce_diagnostics(row):
    """Preserve complete rows; select the same calls as analyze.py's slow cohort."""
    result = copy.deepcopy(row)
    reductions = {}
    for phase in ("warmup", "measurement"):
        diagnostic = result["result"][phase]["diagnostic"]
        groups = diagnostic.pop("worker_joint_samples")
        joined = [dict(worker=worker, operation_index=index, values=values)
                  for worker, group in enumerate(groups)
                  for index, values in enumerate(group)]
        keep = max(1, math.ceil(len(joined) / 100))
        # Python's stable sort preserves original worker/order for service ties.
        retained = sorted(joined, key=lambda r: r["values"][0], reverse=True)[:keep]
        reduction = {
            "original_samples": len(joined), "retained_samples": keep,
            "omitted_samples": len(joined) - keep,
            "original_worker_lengths": [len(group) for group in groups],
            "original_joint_canonical_sha256": sha(compact(groups)),
            "selection": "top ceil(N/100) complete calls by service_ns descending; stable worker/order ties",
            "full_joint_observations_retained": False,
        }
        diagnostic["retained_joint_samples"] = retained
        diagnostic["retention"] = reduction
        reductions[phase] = reduction
    return result, reductions


def read_bundle(output):
    receipt = json.loads((output / "receipt.json").read_text())
    data = (output / "evidence.jsonl.gz").read_bytes()
    assert sha(data) == receipt["bundle_sha256"], "bundle SHA256 mismatch"
    records = [json.loads(line) for line in gzip.decompress(data).splitlines()]
    assert len(records) == receipt["file_count"]
    indexed = {}
    for record in records:
        checked_path(record["path"])
        assert record["path"] not in indexed, "duplicate file"
        assert sha(record["text"].encode()) == record["retained_text_sha256"]
        assert record["source_sha256"] == receipt["input_files"][record["path"]]["sha256"]
        assert record["source_bytes"] == receipt["input_files"][record["path"]]["bytes"]
        if not record["reductions"]:
            assert record["retained_text_sha256"] == record["source_decoded_sha256"]
        indexed[record["path"]] = record
    assert set(indexed) == set(receipt["input_files"])
    return receipt, indexed


def verify(output):
    receipt, records = read_bundle(output)
    audit = analyze.Audit()
    topology = {}
    summaries = json.loads(records["analysis/diagnostic-summary.json"]["text"])
    by_diagnostic = {(r["dataset"], r["index"]): r for r in summaries["runs"]}
    original_joint = retained_joint = total_runs = 0
    for dataset, expected_count in EXPECTED.items():
        prefix = "formal/" + dataset + "/"
        meta = json.loads(records[prefix + "manifest.json"]["text"])
        index = [json.loads(line) for line in records[prefix + "index.jsonl"]["text"].splitlines()]
        complete = json.loads(records[prefix + "COMPLETE.json"]["text"])
        assert len(index) == len(meta["runs"]) == complete["runs"] == expected_count
        assert meta["source_revision"]["stdout"].strip() == SOURCE
        assert complete["elf_sha256"] == meta["elf_sha256"]
        assert Counter(map(analyze.case_key, meta["runs"])) == Counter(analyze.expected_cases(meta["plan"]).keys())
        assert {name for name in records if name.startswith(prefix) and "/run-" in name} == {
            prefix + entry["file"] for entry in index}
        for number, entry in enumerate(index, 1):
            record = records[prefix + entry["file"]]
            row = json.loads(record["text"])
            assert number == row["index"] == entry["index"]
            assert row["case"] == meta["runs"][number - 1] == entry["case"]
            assert record["source_sha256"] == entry["sha256"]
            analyze.validate_row(row, row["case"], meta, meta["plan"], record["path"], audit, topology)
            total_runs += 1
            if dataset != "regression-diagnostic":
                assert not record["reductions"]
                continue
            for phase in ("warmup", "measurement"):
                diagnostic = row["result"][phase]["diagnostic"]
                retained = diagnostic["retained_joint_samples"]
                reduction = diagnostic["retention"]
                assert "worker_joint_samples" not in diagnostic
                assert diagnostic["fields"] == analyze.JOINT_FIELDS
                assert len(retained) == reduction["retained_samples"] == math.ceil(reduction["original_samples"] / 100)
                assert reduction["original_samples"] == row["result"][phase]["completed"]
                assert len({(r["worker"], r["operation_index"]) for r in retained}) == len(retained)
                assert all(0 <= r["worker"] < len(reduction["original_worker_lengths"])
                           and 0 <= r["operation_index"] < reduction["original_worker_lengths"][r["worker"]]
                           and len(r["values"]) == 13 for r in retained)
                assert all(a["values"][0] >= b["values"][0] for a, b in zip(retained, retained[1:]))
                if phase == "measurement":
                    reference = by_diagnostic[dataset, number]
                    assert analyze.cohort([r["values"] for r in retained]) == reference["slowest_one_percent"]
                original_joint += reduction["original_samples"]
                retained_joint += len(retained)
    assert not audit.errors, audit.errors
    assert total_runs == 152 and original_joint == 130000 and retained_joint == 1300
    local_runs = 0
    for dataset, count in (("local-smoke", 30), ("local-diagnostic", 10)):
        prefix = dataset + "/"
        index = [json.loads(line) for line in records[prefix + "index.jsonl"]["text"].splitlines()]
        complete = json.loads(records[prefix + "COMPLETE.json"]["text"])
        assert len(index) == complete["runs"] == count
        for entry in index:
            record = records[prefix + entry["file"]]
            row = json.loads(record["text"])
            assert not record["reductions"] and record["source_sha256"] == entry["sha256"]
            assert row["index"] == entry["index"] and row["case"] == entry["case"]
            local_runs += 1
    return {"schema": 1, "status": "passed", "bundle_sha256": receipt["bundle_sha256"],
            "file_count": len(records), "all_runs_retained": total_runs,
            "unchanged_row_checks": audit.checks, "errors": audit.errors,
            "warnings": audit.warnings, "diagnostic_joint_samples_original": original_joint,
            "diagnostic_joint_samples_retained": retained_joint,
            "diagnostic_tail_cohorts_recomputed_exactly": 10,
            "separate_local_preflight_runs_preserved": local_runs,
            "local_scope": "These 30 smoke and 10 local diagnostic runs are not part of the 152 formal observations; their original dirty/source and admission labels remain unchanged.",
            "full_diagnostic_raw_revalidation": False,
            "scope": "Retained aggregate/oracle/HDR/resource/topology checks and exact slow-cohort recomputation. Full diagnostic-body checks require the original archive."}


def pack(args):
    original_audit = json.loads((args.analysis / "validation.json").read_text())
    assert original_audit["status"] == "passed" and not original_audit["errors"]
    assert original_audit["expected_source"] == SOURCE
    assert original_audit["retained_rows"] == original_audit["valid_rows"] == 152
    if args.output.exists():
        assert args.replace, "output exists; --replace may replace only this script's four prior output files"
        assert {p.name for p in args.output.iterdir()} <= {
            "evidence.jsonl.gz", "receipt.json", "verification.json", "README.md"}
    args.output.mkdir(parents=True, exist_ok=args.replace)
    records = []
    files = {}
    originals = {}
    sources = [("formal", args.formal), ("analysis", args.analysis)]
    for name in LOCAL:
        source = args.formal.parent / name
        assert source.exists(), f"missing local evidence: {source}"
        sources.append((name, source))
    for label, root in sources:
        for path in ([root] if root.is_file() else sorted(root.rglob("*"))):
            if not path.is_file():
                continue
            assert not path.is_symlink()
            source = path.read_bytes()
            key = label if root.is_file() else label + "/" + path.relative_to(root).as_posix()
            decoded = gzip.decompress(source) if path.suffix == ".gz" else source
            text = decoded.decode()
            reductions = {}
            if key.startswith("formal/regression-diagnostic/run-"):
                reduced, reductions = reduce_diagnostics(json.loads(text))
                text = compact(reduced).decode()
            files[key] = {"sha256": sha(source), "bytes": len(source)}
            originals[key] = path
            records.append({"path": key, "source_sha256": sha(source),
                            "source_bytes": len(source), "source_gzip": path.suffix == ".gz",
                            "source_decoded_sha256": sha(decoded),
                            "retained_text_sha256": sha(text.encode()),
                            "reductions": reductions, "text": text})
    for path, digest in original_audit["input_files_sha256"].items():
        suffix = path.split("/evidence/formal/", 1)
        assert len(suffix) == 2 and files["formal/" + suffix[1]]["sha256"] == digest, path
    archive_receipts = []
    archive_members = set()
    for filename, (artifact_id, run_id, digest, expires_at, prefix) in ARCHIVES.items():
        data = (args.archives / filename).read_bytes()
        assert sha(data) == digest, filename
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            names = [x for x in archive.namelist() if not x.endswith("/")]
            for name in names:
                checked_path(name)
                key = "formal/" + prefix + name
                assert key not in archive_members and sha(archive.read(name)) == files[key]["sha256"], key
                archive_members.add(key)
        archive_receipts.append({"filename": filename, "bytes": len(data), "sha256": digest,
                                 "artifact_id": artifact_id, "workflow_run": RUN + str(run_id),
                                 "artifact_api": "https://api.github.com/repos/nazozero/nazo-state/actions/artifacts/" + str(artifact_id),
                                 "expires_at_observed_utc": expires_at, "file_count": len(names),
                                 "extraction_prefix": "formal/" + prefix})
    assert archive_members == {name for name in files if name.startswith("formal/")}
    payload = b"".join(compact(record) + b"\n" for record in records)
    bundle = gzip.compress(payload, compresslevel=9, mtime=0)
    (args.output / "evidence.jsonl.gz").write_bytes(bundle)
    # Inputs remain untouched and must not have changed during the reduction.
    assert all(sha(path.read_bytes()) == files[name]["sha256"] for name, path in originals.items())
    receipt = {"schema": 1, "measured_source": SOURCE, "generator_sha256": sha(Path(__file__).read_bytes()),
               "format": "UTF-8 JSONL compressed once with gzip level 9; each record contains path, original identities and retained UTF-8 text",
               "bundle_sha256": sha(bundle), "bundle_bytes": len(bundle), "jsonl_bytes": len(payload),
               "file_count": len(records), "input_files": files, "original_archives": archive_receipts,
               "source_files_bytes": sum(r["bytes"] for r in files.values()),
               "formal_and_analysis_bytes": sum(r["bytes"] for name, r in files.items()
                                                 if name.startswith(("formal/", "analysis/"))),
               "original_zip_bytes": sum(r["bytes"] for r in archive_receipts),
               "original_validation": {k: original_audit[k] for k in ("status", "checks", "retained_rows", "valid_rows")},
               "run_counts": EXPECTED, "selection": "all runs retained, regardless of favorable or adverse outcome",
               "separate_local_inputs": LOCAL,
               "local_scope": "Allocation census, test/fault records, ptrace rejection, original preflight, and all 30 smoke plus 10 local diagnostic runs/analysis are retained without reduction. They are not formal performance observations and are not pooled with the 152-run campaign.",
               "adoption": "prefix candidate rejected for general adoption; baseline retained",
               "loss_boundary": "Only diagnostic worker_joint_samples are reduced: preserve each run's slowest complete-call 1% (120 measurement, 10 warmup), with worker/index identities. Full diagnostic summaries and every other run field are retained. Omitted raw diagnostic vectors cannot be reconstructed from this package.",
               "raw_availability": "Original ZIP hashes and Actions references are recorded. The observed artifacts expire on 2026-12-07 UTC; access after expiration is not promised. Local raw files were not modified or deleted."}
    (args.output / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    report = verify(args.output)
    (args.output / "verification.json").write_text(json.dumps(report, indent=2) + "\n")
    write_readme(args.output, receipt, report)
    print(json.dumps({"output": str(args.output), "bundle_bytes": len(bundle),
                      "all_files_bytes": sum(p.stat().st_size for p in args.output.iterdir()),
                      "source_files_bytes": receipt["source_files_bytes"],
                      "status": report["status"], "runs": report["all_runs_retained"]}))


def write_readme(output, receipt, report):
    text = f"""# Compact complete-path evidence

Measured source: `{SOURCE}`. All **152** planned runs are retained: 90 normal,
40 fixed-topology ablations, 10 intrusive diagnostic runs and 12 lifecycle runs.
The prefix candidate is rejected for general adoption; adverse runs are not filtered.

`evidence.jsonl.gz` is a single ordinary gzip-compressed JSONL stream. Each line
contains a file's original path, original SHA-256/size, decoded SHA-256, retained
text SHA-256, optional reduction description, and its UTF-8 `text` content. No
custom numeric encoding is used. `receipt.json` inventories every input and the
four original ZIP identities; `verification.json` records the retained-data check.

## What remains complete

All normal/ablation/lifecycle run objects are unchanged after decompression,
including full warmup and measurement HDR buckets, per-worker timing/completion,
CPU, RSS/PSS, topology maps, disk/lifecycle data, exact-state oracle flags and
failures/stderr. Every manifest, original index and COMPLETE record is retained.
All syscall traces/summary, fault results, and all four analysis outputs are also
retained. The raw 17,040-check validation report is included without alteration.

Separate local evidence is preserved in full: all six allocation-probe JSONs and
their summary; local tests and syscall-fault results; the denied ptrace attempt;
the initial preflight; and every file of local-smoke, local-diagnostic and
local-analysis. The 30 smoke plus 10 local diagnostic runs remain preflight
evidence with their original source/dirty-state/sample limitations. They are not
included in or pooled with the 152 formal runs. No local joint rows are reduced.

## Explicit diagnostic reduction

Each diagnostic run retains its slowest **120 measurement calls** (1% of 12,000)
and **10 warmup calls** (1% of 1,000). Every retained call keeps its own complete
13-value joint row and original worker/operation index. Selection matches the
analysis's stable descending-service sort, including tie order; stage percentiles
are never combined into synthetic calls. All other diagnostic-run fields and the
complete all-call diagnostic summaries remain.

Exactly **130,000 original joint rows become 1,300 retained rows**. The remaining
128,700 joint rows are not in this package. Whole-cohort summary values remain
audited results, but the omitted rows cannot be reconstructed or independently
repartitioned from the summaries. This is **not a full raw diagnostic archive**.
The package check recomputes all ten retained slow-cohort summaries exactly and
performs {report['unchanged_row_checks']:,} aggregate/oracle/HDR/resource/topology checks;
it does not repeat the raw diagnostic-body checks that require omitted rows.

## Read or verify

From the repository root:

```sh
python3 research/persistence-regression/retain_evidence.py verify
```

The check reads the package and original analysis functions; it runs no workload.
To inspect any retained file directly:

```python
import gzip, json
from pathlib import Path
p = Path("research/persistence-regression/evidence/retained/evidence.jsonl.gz")
with gzip.open(p, "rt") as stream:
    for line in stream:
        record = json.loads(line)
        if record["path"] == "analysis/diagnostic-summary.json":
            print(record["text"])
```

To produce readable files in a new scratch directory:

```sh
python3 research/persistence-regression/retain_evidence.py extract \\
  --destination /tmp/nazo-regression-retained
```

`EXTRACTION_RECEIPT.json` records the input bundle hash, source/output paths,
source and retained decoded hashes, extracted hashes, and whether original bytes
were reproduced. Normal gzip files are recompressed; decoded text is exact, but
different zlib versions may produce different compressed bytes. Reduced diagnostic objects are named
`run-NNN.partial.json`, never disguised as complete raw records. Original indexes
remain unchanged and continue to identify original full-data gzip hashes. Thus
the extracted partial tree is not valid input to the full `analyze.py` raw gate.

For the full original gate, obtain all four original Actions ZIPs while available,
verify the receipt's SHA-256 values and use each archive's `extraction_prefix` to
restore the original layout under a new directory:

| Archive | Extract under |
| --- | --- |
| main.zip | `<new-directory>/formal/` |
| ablation.zip | `<new-directory>/formal/` |
| controls.zip | `<new-directory>/formal/controls/` |
| syscalls.zip | `<new-directory>/formal/syscalls/` |

Then run the unchanged full gate:

```sh
python3 research/persistence-regression/analyze.py \\
  --evidence <new-directory>/formal --output <new-analysis-directory>
```

The raw artifact references and observed expiration times are in `receipt.json`.
The observed expiration is **2026-12-07 UTC**; later retrieval is not guaranteed.

## Size and integrity

The bundle is **{receipt['bundle_bytes']:,} bytes** versus
**{receipt['source_files_bytes']:,} bytes** for formal, analysis and separate local
inputs (already including per-run gzip compression), a
**{(1-receipt['bundle_bytes']/receipt['source_files_bytes'])*100:.2f}%** reduction before the small receipt/readme files.
Formal plus formal-analysis inputs alone are **{receipt['formal_and_analysis_bytes']:,} bytes**.
All four downloaded ZIPs total **{receipt['original_zip_bytes']:,} bytes**.
Every archive member was compared to the original formal files before packing.
No source evidence, production file or analyzer was modified or deleted.

Bundle SHA-256: `{receipt['bundle_sha256']}`.
"""
    (output / "README.md").write_text(text)


def extract(output, destination):
    receipt, records = read_bundle(output)
    destination.mkdir(parents=True, exist_ok=False)
    identities = []
    for name, record in records.items():
        relative = checked_path(name)
        if record["reductions"]:
            relative = relative.with_name(relative.name.removesuffix(".json.gz") + ".partial.json")
        path = destination / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        data = record["text"].encode()
        if record["source_gzip"] and not record["reductions"]:
            buffer = io.BytesIO()
            with gzip.GzipFile(filename=path.name, mode="wb", fileobj=buffer, mtime=0) as stream:
                stream.write(data)
            data = buffer.getvalue()
        path.write_bytes(data)
        identities.append({"path": str(relative), "source_path": name,
                           "source_sha256": record["source_sha256"],
                           "source_decoded_sha256": record["source_decoded_sha256"],
                           "retained_decoded_sha256": record["retained_text_sha256"],
                           "extracted_sha256": sha(data), "original_bytes_reproduced": sha(data) == record["source_sha256"],
                           "diagnostic_partial": bool(record["reductions"])})
    extraction = {"schema": 1, "bundle_sha256": receipt["bundle_sha256"],
                  "file_count": len(records),
                  "original_bytes_reproduced": sum(r["original_bytes_reproduced"] for r in identities),
                  "diagnostic_partial_files": sum(r["diagnostic_partial"] for r in identities),
                  "gzip_note": "Decoded content is exact for every nonreduced file; compressed-byte identity can depend on the zlib version.",
                  "files": identities}
    (destination / "EXTRACTION_RECEIPT.json").write_text(json.dumps(extraction, indent=2) + "\n")
    print(json.dumps({"extracted": len(records), "destination": str(destination),
                      "diagnostic_partial_files": sum(r["diagnostic_partial"] for r in identities)}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("pack", "verify", "extract"))
    parser.add_argument("--formal", type=Path, default=HERE / "evidence" / "formal")
    parser.add_argument("--analysis", type=Path, default=HERE / "evidence" / "analysis")
    parser.add_argument("--archives", type=Path, default=HERE.parents[2] / "downloads")
    parser.add_argument("--output", type=Path, default=HERE / "evidence" / "retained")
    parser.add_argument("--destination", type=Path)
    parser.add_argument("--replace", action="store_true", help="replace only this script's prior retained package")
    args = parser.parse_args()
    if args.action == "pack":
        pack(args)
    elif args.action == "verify":
        print(json.dumps(verify(args.output), indent=2))
    else:
        assert args.destination, "extract requires --destination"
        extract(args.output, args.destination)


if __name__ == "__main__":
    main()
