#!/usr/bin/env python3
"""Verify the compact member archive and independently recalculate the closed study."""
import argparse
import ast
import hashlib
import importlib.util
import json
from pathlib import Path
import sys
import tarfile

sys.dont_write_bytecode = True


def require(value, message):
    if not value:
        raise AssertionError(message)


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    root = args.package.resolve()
    manifest = json.loads((root / "manifest.json").read_text())
    require(manifest["original_zip"]["container_bytes_included"] is False, "ZIP container scope differs")
    archive = root / manifest["archive"]["filename"]
    require(digest(archive) == manifest["archive"]["sha256"] and archive.stat().st_size == manifest["archive"]["bytes"], "Archive identity differs")
    for name, receipt in manifest["review_sources"].items():
        path = root / "review" / name
        require(digest(path) == receipt["sha256"] and path.stat().st_size == receipt["bytes"], "Review source differs")
    original_ast = ast.parse((root / "review/audit_zip_original.py").read_text())
    portable_ast = ast.parse((root / "review/audit_ordinary.py").read_text())
    for name in manifest["unchanged_numeric_and_command_function_asts"]:
        left = next(n for n in original_ast.body if isinstance(n, ast.FunctionDef) and n.name == name)
        right = next(n for n in portable_ast.body if isinstance(n, ast.FunctionDef) and n.name == name)
        require(ast.dump(left, include_attributes=False) == ast.dump(right, include_attributes=False), "Recalculation function changed: " + name)
    spec = importlib.util.spec_from_file_location("ordinary_recompute", root / "review/audit_ordinary.py")
    audit = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(audit)

    class Members(audit.Archive):
        binary_scope = "Nine ELF bodies are absent. Retained receipts match the earlier independently streamed original-ZIP audit; this portable check does not rehash missing bodies."

        def __init__(self):
            self.path = archive
            self.tar = tarfile.open(archive, "r:xz")
            self.members = manifest["members"]
            self.available = {name for name, item in self.members.items() if item["body_included"]}
            self.excluded = set(self.members) - self.available
            require(len(self.members) == 519 and len(self.available) == 510 and len(self.excluded) == 9, "Member cardinality differs")
            tar_members = self.tar.getmembers()
            require(len(tar_members) == 510 and {m.name for m in tar_members} == self.available
                    and all(m.isfile() for m in tar_members), "Unexpected TAR members")
            total = 0
            for member in tar_members:
                item = self.members[member.name]
                require(member.size == item["bytes"], "Member size differs")
                with self.tar.extractfile(member) as source:
                    require(audit.hash_stream(source) == item["sha256"], "Member SHA differs: " + member.name)
                total += member.size
            require(total == manifest["archive"]["included_member_bytes"] == 29570114, "Included byte count differs")
            self.root = self.json("result.json")
            self.prefix = self.root["source"]["path"].removesuffix("worktrees/source")
            require(self.prefix.endswith("/"), "Unexpected recorded output prefix")
            self.checked_receipts = set()
            self.missing_elf_receipts = set()

        def bytes(self, name):
            require(name in self.available, "Attempt to read an absent member body: " + name)
            return self.tar.extractfile(name).read()

        def verify_elf_magic(self, name):
            require(name in self.excluded, "Unexpected ELF-body scope")
            self.missing_elf_receipts.add(name)

    members = Members()
    prior = json.loads((root / "validation/original-zip-audit.json").read_text())
    require(prior["independent_audit_passed"] is True and prior["archive_sha256"] == manifest["original_zip"]["sha256"]
            and prior["archive_bytes"] == manifest["original_zip"]["bytes"], "Original ZIP audit identity differs")
    require({name: {key: item[key] for key in ("bytes", "sha256")} for name, item in manifest["members"].items()}
            == prior["verified_archive_members"], "All-519 member hash map differs")
    declaration = members.json("declaration.json")
    require(declaration["requested_ref"] == audit.PRODUCT and declaration["profile"] == audit.PROFILE
            and declaration["AA_bounds"] == audit.BOUNDS, "Study declaration differs")
    for receipt in members.json("harness-manifest.json").values():
        members.receipt(receipt)
    for receipt in members.json("plans-manifest.json").values():
        members.receipt(receipt)
    builds, build_manifests, natural = audit.audit_builds(members)
    panels = audit.audit_panels(members, build_manifests)
    require(builds == prior["builds"] and panels == prior["panels"], "Independent numerical/build recomputation differs")
    require({k: v for k, v in natural.items() if k != "binary_scope"}
            == {k: v for k, v in prior["natural_control"].items() if k != "binary_scope"}, "Natural control differs")
    require(members.missing_elf_receipts == members.excluded, "Not all excluded ELF receipts were linked")
    receipts = json.loads((root / "metadata/receipts.json").read_text())["files"]
    for name, receipt in receipts.items():
        path = root / "metadata" / name
        require(digest(path) == receipt["sha256"] and path.stat().st_size == receipt["bytes"], "GitHub metadata/log differs")
    run = json.loads((root / "metadata/run.json").read_text())
    artifacts = json.loads((root / "metadata/artifacts.json").read_text())["artifacts"]
    artifact = next(item for item in artifacts if item["id"] == 16527918480)
    require(run["id"] == 48793310835 and run["status"] == "completed" and run["conclusion"] == "failure"
            and run["head_sha"] == manifest["original_zip"]["research_head"], "Workflow identity differs")
    require(artifact["digest"] == "sha256:" + manifest["original_zip"]["sha256"]
            and artifact["size_in_bytes"] == manifest["original_zip"]["bytes"], "Original artifact API receipt differs")
    receipt = {"passed": True, "preserved_members_verified": 510, "preserved_member_bytes_verified": 29570114,
        "original_member_hashes_linked": 519, "excluded_ELF_bodies": 9, "ELF_bodies_rehashed_offline": 0,
        "original_ZIP_container_included": False, "raw_windows_recomputed": sum(p["observed_runs"] for p in panels.values()),
        "case_summaries_recomputed": sum(len(p["cases"]) for p in panels.values()),
        "study_status": members.root["status"], "union_AB_executed": False,
        "archive_sha256": digest(archive), "original_zip_sha256": manifest["original_zip"]["sha256"],
        "scope": members.binary_scope, "product_execution": False}
    require(receipt["raw_windows_recomputed"] == 144 and receipt["case_summaries_recomputed"] == 18
            and receipt["study_status"] == "stopped_AA_gate", "Closed-study cardinality/status differs")
    if args.output:
        args.output.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
