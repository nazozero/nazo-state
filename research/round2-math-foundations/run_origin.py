#!/usr/bin/env python3
"""Sequential finite SAT experiments. This is not a hardware benchmark."""
import argparse
import datetime
import hashlib
import json
import pathlib
import resource
import subprocess
import time

ROOT = pathlib.Path(__file__).resolve().parent
REPO = ROOT.parents[1]
BINARY = ROOT / "prototype/target/release/origin"
LIMIT = 32 * 1024 * 1024


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("suite", choices=["anchors", "open-case", "witness-open", "rank-open", "rank-cuts"])
    args = parser.parse_args()
    # No adaptive retries or parameter changes within these declared suites.
    cases = [(2, 3, 0), (2, 3, 1), (4, 2, 0), (4, 3, 0), (4, 3, 1)] if args.suite == "anchors" else [(4, 4, 1)]
    mode = {"witness-open": "witness", "rank-open": "rank-solve", "rank-cuts": "rank-cuts-solve"}.get(args.suite, "solve")
    rank = args.suite in ("rank-open", "rank-cuts")
    out = ROOT / "results/origin" / args.suite
    out.mkdir(parents=True, exist_ok=True)
    if (out / "manifest.json").exists():
        raise SystemExit("Existing manifest preserved; inspect it and preregister a distinct follow-up instead of overwriting evidence.")
    manifest = {
        "suite": args.suite,
        "kind": "finite certificate search; not engine timing",
        "mode": mode,
        "negative_proof_enabled": mode in ("solve", "rank-solve", "rank-cuts-solve"),
        "representation": "uniform_rank_equivariant" if rank else "finite_alphabet",
        "encoding_variant": "rank_coverage_full_partial_multiplicity_v1" if args.suite == "rank-cuts" else None,
        "git_source": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=REPO, text=True).strip(),
        "rustc": subprocess.check_output([str(pathlib.Path.home() / ".cargo/bin/rustc"), "+1.100.0", "-Vv"], text=True),
        "source_sha256": {str(p.relative_to(ROOT)): digest(p) for p in sorted((ROOT / "prototype/src").glob("*.rs"))},
        "lockfile_sha256": digest(ROOT / "prototype/Cargo.lock"),
        "model_document_sha256": digest(ROOT / "FINITE_MODEL.md"),
        "rank_model_document_sha256": digest(ROOT / "RANK_MODEL.md") if rank else None,
        "cut_proof_document_sha256": digest(ROOT / "RANK_CUTS.md") if args.suite == "rank-cuts" else None,
        "cut_equivalence_record_sha256": digest(ROOT / "reviews/rank-cuts/rup-results.json") if args.suite == "rank-cuts" else None,
        "runner_sha256": digest(pathlib.Path(__file__)),
        "binary_sha256": digest(BINARY),
        "proof_file_limit_bytes": LIMIT,
        "canonical_singletons": True,
        "trials": [],
    }

    def save():
        p = out / "manifest.json"
        with p.open("w") as f:
            json.dump(manifest, f, indent=2)
            f.write("\n")
            f.flush()
            import os
            os.fsync(f.fileno())

    def limits():
        resource.setrlimit(resource.RLIMIT_FSIZE, (LIMIT, LIMIT))

    save()
    for m, u, d in cases:
        name = f"m{m}-u{u}-d{d}"
        result = out / f"{name}.json"
        if result.exists():
            raise SystemExit(f"Refusing to overwrite completed/partial raw evidence: {result}")
        cmd = [str(BINARY), mode, str(m), str(u), str(d), str(result), "canonical"]
        row = {"case": name, "command": cmd, "start_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
               "wall_budget_seconds": 60 if args.suite == "anchors" else 300, "status": "started"}
        manifest["trials"].append(row)
        save()
        if mode in ("witness", "rank-solve", "rank-cuts-solve"):
            cnf = out / f"{name}.cnf"
            export_mode = {"rank-solve": "rank-cnf", "rank-cuts-solve": "rank-cuts-cnf"}.get(mode, "cnf")
            export = [str(BINARY), export_mode, str(m), str(u), str(d), str(cnf), "canonical"]
            exported = subprocess.run(export, capture_output=True, text=True, check=True)
            row["formula"] = {"command": export, "counts": json.loads(exported.stdout),
                              "bytes": cnf.stat().st_size, "sha256": digest(cnf)}
            save()
            if args.suite == "rank-cuts" and row["formula"]["sha256"] != "569f3586bb9d06a57863c3b9aba9e6e058f3419dd0206be9bd19c073357eee68":
                row["status"] = "formula_identity_rejected_no_search"
                save()
                raise SystemExit("Augmented formula differs from the independently certified preflight; search was not started.")
        start = time.monotonic()
        with (out / f"{name}.stdout").open("w") as stdout, (out / f"{name}.stderr").open("w") as stderr:
            try:
                p = subprocess.run(cmd, stdout=stdout, stderr=stderr, timeout=row["wall_budget_seconds"],
                                   preexec_fn=limits, check=False)
                row["exit_code"] = p.returncode
                row["status"] = "completed" if p.returncode == 0 else "failed_no_new_verdict"
            except subprocess.TimeoutExpired:
                row["status"] = "wall_budget_exhausted_no_verdict"
                row["exit_code"] = None
        row["search_resource_wall_seconds"] = time.monotonic() - start
        row["finish_utc"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        row["files"] = {p.name: {"bytes": p.stat().st_size, "sha256": digest(p)} for p in out.glob(name + ".*")}
        save()
        print(json.dumps({k: row[k] for k in ["case", "status", "exit_code"]}), flush=True)
        if row["status"] != "completed":
            raise SystemExit("Unfinished case preserved; inspect and checkpoint before a distinct follow-up.")


if __name__ == "__main__":
    main()
