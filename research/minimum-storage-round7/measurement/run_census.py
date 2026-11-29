#!/usr/bin/env python3
"""Run only the independent counter binary; no timing interpretation."""
import argparse
import io
import json
from pathlib import Path
import subprocess
import tarfile
from run import REPO, ROOT, capture, save, sha, sources, unchanged


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--source", required=True)
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--name", required=True)
    args = p.parse_args()
    assert args.name.replace("-", "").replace("_", "").isalnum()
    assert capture(["git", "rev-parse", "HEAD"]) == args.source
    bound = sources(args.source)
    binary_hash = sha(args.binary.read_bytes())
    plan = json.loads((ROOT / "census/PLAN.json").read_text())
    destination = ROOT / "results" / args.name
    if destination.exists():
        raise RuntimeError("refuse to overwrite census")
    destination.mkdir(parents=True)
    receipt = dict(source=args.source, source_sha256=bound, binary_sha256=binary_hash,
                   plan=plan, classification=plan["classification"], status="running", runs=[])
    collected = []
    count = 0
    try:
        with tarfile.open(destination / "raw.tar.gz", "w:gz", compresslevel=9) as archive:
            for case in plan["cases"]:
                for key in case["keys"]:
                    for mode in case["modes"]:
                        context = dict(case, key=key, mode=mode)
                        command = [str(args.binary)] + [a.format_map(context) for a in plan["arguments"]]
                        run = subprocess.run(command, cwd=REPO, capture_output=True, timeout=60)
                        name = f"{count:03d}-{mode}-{key}-{case['value']}-{case['scenario']}"
                        for suffix, data in [("stdout", run.stdout), ("stderr", run.stderr)]:
                            info = tarfile.TarInfo(name + "." + suffix)
                            info.size = len(data)
                            archive.addfile(info, io.BytesIO(data))
                        item = dict(name=name, context=context, command=command,
                                    exit_code=run.returncode, stdout_sha256=sha(run.stdout), stderr_sha256=sha(run.stderr))
                        receipt["runs"].append(item)
                        save(destination / "manifest.json", receipt)
                        if run.returncode:
                            raise RuntimeError(run.stderr.decode())
                        rows = [json.loads(line) for line in run.stdout.splitlines() if line]
                        last = rows[-1]["observation"]
                        assert last["phase"] == "destroy"
                        counts = last["counts"]
                        assert counts["requested_live_bytes"] == 0
                        assert counts["allocated_bytes"] == counts["freed_bytes"]
                        assert counts["values_created"] == counts["values_destroyed"]
                        assert counts["key_hash_calls"] == counts["hasher_finish_calls"]
                        for row in rows:
                            assert "elapsed_ns" not in row
                        collected += [dict(context=context, row=row) for row in rows]
                        count += 1
        assert count == plan["expected_processes"]
        assert len(collected) == plan["expected_rows"]
        unchanged(bound)
        assert sha(args.binary.read_bytes()) == binary_hash
        save(destination / "observations.json", collected)
        receipt.update(status="complete", accepted=True, observations=len(collected), raw_sha256=sha((destination / "raw.tar.gz").read_bytes()))
        save(destination / "manifest.json", receipt)
        print(f"complete: {count} counter processes, {len(collected)} rows; no timings")
    except BaseException as error:
        receipt.update(status="failed", accepted=False, error=repr(error))
        save(destination / "manifest.json", receipt)
        raise


if __name__ == "__main__":
    main()
