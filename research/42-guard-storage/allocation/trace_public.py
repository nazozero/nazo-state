"""Count malloc(32) at attributed PCs in the actual public ELF. No timing claims."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

here = Path(__file__).resolve().parent
parser = argparse.ArgumentParser()
parser.add_argument("base", type=Path)
parser.add_argument("candidate", type=Path)
parser.add_argument("output", type=Path)
args = parser.parse_args()
results = {}
with tempfile.TemporaryDirectory() as td:
    tmp = Path(td)
    lib = tmp / "count.so"
    subprocess.run(["cc", "-O2", "-shared", "-fPIC", str(here / "public_malloc.c"),
                    "-ldl", "-o", str(lib)], check=True)
    for label, elf in [("base", args.base.resolve()), ("candidate", args.candidate.resolve())]:
        results[label] = {"elf_sha256": hashlib.sha256(elf.read_bytes()).hexdigest(), "runs": []}
        for threads in (1, 4):
            report = tmp / "counts.tsv"
            cmd = [str(elf), "--engine", "nazo", "--workload", "tx2", "--mode", "memory",
                   "--pass", "verify", "--threads", str(threads), "--shards", "256",
                   "--keys", "1024", "--payload", "64", "--seconds", "0.08", "--warmup", "0.02",
                   "--seed", "42", "--pipeline", "1", "--directory", str(tmp / "data")]
            proc = subprocess.run(cmd, env={**os.environ, "LD_PRELOAD": str(lib),
                "NAZO_MALLOC_REPORT": str(report)}, capture_output=True, check=True)
            data = json.loads(proc.stdout)["result"]
            ops = sum(data[p]["transactions"] for p in ("measurement", "warmup"))
            assert ops > 1024 and data["oracle"]["passed"]
            sites = []
            for line in report.read_text().splitlines():
                module, pc, n = line.split("\t")
                item = dict(module="acceptance-closed" if module == elf.name else module,
                            pc=pc, count=int(n))
                if module == elf.name and int(n) >= ops // 2:
                    symbols = subprocess.check_output(["addr2line", "-fiC", "-e", elf, pc],
                                                       text=True).splitlines()
                    item["inline_chain"] = [s.rsplit("/", 1)[-1] if s.startswith("/") else s for s in symbols]
                sites.append(item)
            sites.sort(key=lambda row: -row["count"])
            total = sum(r["count"] for r in sites)
            if label == "base":
                assert any(r["count"] == ops and "transact" in str(r.get("inline_chain", ""))
                           for r in sites)
            else:
                assert total < ops
            results[label]["runs"].append(dict(workers=threads, verify_keys=data["oracle"]["verified_keys"],
                tx_including_warmup=ops, total_process_malloc32=total, sites=sites))
args.output.write_text(json.dumps(results, indent=2) + "\n")
