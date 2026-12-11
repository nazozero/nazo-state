#!/usr/bin/env python3
"""Authorized bounded supplement to the preserved first audit, not a rerun.

One ZipFile instance; exact named members only. Plans are written and printed
before each body read. Inventory is read as an index, never as an instruction
to stream its 110,561 referenced members. Actual ELF/metrics are not opened.
"""
import datetime as dt
import hashlib
import json
from pathlib import Path, PurePosixPath
import sys
import zipfile

sys.dont_write_bytecode = True
from hot_source_v1 import codegen

ROOT = Path("/workspace/scratch/024e410a9d99/g-results")
FIRST = ROOT / "ts-bind-hot-original-first"
DEST = ROOT / "ts-bind-hot-compiler-diagnostic-first"
LIMIT = 64 * 1024 * 1024


def now():
    return dt.datetime.now(dt.timezone.utc).isoformat()


def write(name, value):
    path = DEST / name
    with path.open("x") as stream:
        json.dump(value, stream, sort_keys=True, indent=2, allow_nan=False)
        stream.write("\n")


def main():
    DEST.mkdir(parents=True, exist_ok=False)
    summary = json.loads((FIRST / "summary.first.json").read_bytes())
    original = summary["artifact"]
    archive = Path(original["path"])
    if archive.stat().st_size != original["bytes"]:
        raise ValueError("Original archive size changed")
    receipt = dict(schema="session-g.ts-hot.compiler-diagnostic-first.v1", started_at=now(),
                   original_artifact=original,
                   original_first_report=summary["original_first_outputs"]["report.json"],
                   original_inventory_pass_inherited=summary["inventory"],
                   source_reader_sha256=hashlib.sha256(Path(__file__).with_name("hot_source_v1.py").read_bytes()).hexdigest(),
                   diagnostic_source_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                   permitted_total_body_bytes=LIMIT, archive_hash_inherited=True,
                   full_members_rescanned=False, ELF_or_metric_body_read=False,
                   data_read=[], complete=False)
    total = 0
    try:
        with zipfile.ZipFile(archive) as z:
            def info(name):
                value = z.getinfo(name)
                if value.is_dir() or value.flag_bits & 1:
                    raise ValueError("Expected ordinary unencrypted exact member")
                return dict(member=name, bytes=value.file_size, compressed_bytes=value.compress_size,
                            zip_crc32=value.CRC)

            initial = [info("inventory.json"), info("builds/baseline/manifest.json")]
            if sum(x["bytes"] for x in initial) > LIMIT:
                raise ValueError("Initial index/manifest exceeds diagnostic body budget")
            plan = dict(at_utc=now(), exact_members=initial,
                        initial_total_bytes=sum(x["bytes"] for x in initial),
                        hard_total_bytes=LIMIT,
                        next_member_policy="Only the baseline core compiler receipt named by this verified manifest; its exact name and size will be planned separately before read",
                        inventory_scope="Metadata index only; no traversal or reread of referenced member bodies")
            write("read-plan-1.json", plan)
            print(json.dumps({"phase": "planned-1", **plan}), flush=True)
            if sys.stdin.readline().strip() != "read-planned-1":
                raise ValueError("Stopped before planned original members were authorized for this process")

            def read(name, expected=None):
                nonlocal total
                item = info(name)
                if total + item["bytes"] > LIMIT:
                    raise ValueError("Diagnostic total body budget exceeded")
                target = DEST / "original" / name
                target.parent.mkdir(parents=True, exist_ok=True)
                digest, size = hashlib.sha256(), 0
                with z.open(name) as source, target.open("xb") as output:
                    while block := source.read(1024 * 1024):
                        size += len(block)
                        if size > item["bytes"]:
                            raise ValueError("Member exceeds exact planned size")
                        digest.update(block)
                        output.write(block)
                total += size
                value = dict(item, read_at_utc=now(), bytes_read=size, sha256=digest.hexdigest(),
                             retained=str(target), EOF_CRC_checked=True,
                             original_inventory_entry=expected)
                receipt["data_read"].append(value)
                write("read-receipt-%d.json" % len(receipt["data_read"]), value)
                if size != item["bytes"] or (expected is not None and
                    (size != expected["bytes"] or digest.hexdigest() != expected["sha256"])):
                    raise ValueError("Selected original member differs from verified inventory")
                return json.loads(target.read_bytes())

            inventory = read("inventory.json")
            entries = {row["path"]: row for row in inventory["files"]}
            if len(entries) != len(inventory["files"]) or len(entries) != 110561:
                raise ValueError("Original inventory entry count or uniqueness changed")
            manifest = read("builds/baseline/manifest.json", entries["builds/baseline/manifest.json"])
            compiler = manifest["compiler_receipts"]["core"]
            output_root = PurePosixPath("/home/runner/work/_temp/g-ts-hot24-results")
            original_path = PurePosixPath(compiler["receipt"])
            if ".." in original_path.parts or not original_path.is_relative_to(output_root):
                raise ValueError("Original selected compiler path escaped expected output")
            member = original_path.relative_to(output_root).as_posix()
            if not member.startswith("builds/baseline/rustc-argv/") or not member.endswith(".json"):
                raise ValueError("Original selected core compiler receipt is outside exact role folder")
            selected = info(member)
            if total + selected["bytes"] > LIMIT:
                raise ValueError("Selected compiler receipt exceeds diagnostic budget")
            plan2 = dict(at_utc=now(), exact_member=selected, expected_inventory=entries[member],
                         total_body_bytes_after_this=total + selected["bytes"],
                         manifest_selected_role="baseline/core", hard_total_bytes=LIMIT)
            write("read-plan-2.json", plan2)
            print(json.dumps({"phase": "planned-2", **plan2}), flush=True)
            if sys.stdin.readline().strip() != "read-planned-2":
                raise ValueError("Stopped before planned core compiler receipt")
            raw = read(member, entries[member])
            options, effective, cfg, features, outdirs = codegen(raw["argv"])
            producer_equal_only = dict(x.split("=", 1) for x in options if "=" in x)
            producer_cfg = [raw["argv"][i + 1] for i, item in enumerate(raw["argv"][:-1]) if item == "--cfg"]
            difference = dict(raw_member=member, raw_sha256=entries[member]["sha256"],
                role="baseline/core", full_options=options,
                full_effective=effective, original_producer_effective=compiler["effective_codegen"],
                independently_rebuilt_producer_equals_only=producer_equal_only,
                actual_options_agree=compiler["actual_codegen_options"] == options,
                original_effective_agrees_with_full=compiler["effective_codegen"] == effective,
                original_effective_agrees_with_producer_semantics=compiler["effective_codegen"] == producer_equal_only,
                cfg_agrees_with_full=compiler["actual_cfg"] == cfg,
                cfg_agrees_with_producer_semantics=compiler["actual_cfg"] == producer_cfg,
                exact_features_agree=compiler["exact_features"] == sorted(features),
                bare_options=[x for x in options if "=" not in x],
                differing_effective={key: {"actual_full": effective.get(key), "producer_view": compiler["effective_codegen"].get(key)}
                                     for key in set(effective) | set(compiler["effective_codegen"])
                                     if effective.get(key) != compiler["effective_codegen"].get(key)},
                corrected_audit_executed=False, acceptance_conclusion=False)
            write("compiler-view-difference.json", difference)
            receipt.update(complete=True, total_body_bytes=total, member_count=len(receipt["data_read"]),
                           difference_file=str(DEST / "compiler-view-difference.json"))
            print(json.dumps({"phase": "complete", "members": len(receipt["data_read"]),
                              "total_body_bytes": total, "differing_effective": difference["differing_effective"],
                              "legacy_matches": difference["original_effective_agrees_with_producer_semantics"]}), flush=True)
    except BaseException as error:
        receipt["error"] = type(error).__name__ + ": " + str(error)
        raise
    finally:
        receipt["finished_at"] = now()
        receipt["total_body_bytes"] = total
        write("diagnostic-receipt.json", receipt)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
