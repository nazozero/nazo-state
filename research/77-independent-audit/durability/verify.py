#!/usr/bin/env python3
"""Run locally owned, reproducible fault cases against an independently linked frozen rlib."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import struct
import subprocess
from tempfile import TemporaryDirectory
from zlib import crc32

parser = argparse.ArgumentParser()
parser.add_argument("build", type=Path)
parser.add_argument("data", type=Path)
parser.add_argument("output", type=Path)
args = parser.parse_args()
args.data.mkdir(parents=True, exist_ok=True)
elf = args.build / "probe"
shim = args.build / "gates.so"
sha = lambda path: sha256(path.read_bytes()).hexdigest()
receipt = {
    "freeze": "ce9613752e4dcde5eaca050302e612e53300a7e2",
    "probe": sha(elf), "interposer": sha(shim),
    "filesystem": subprocess.check_output(["findmnt","-T",args.data,"-n","-o","TARGET,SOURCE,FSTYPE"], text=True).strip(),
    "cases": []
}


def invoke(case, root, mode, arguments=(), expected=0, environment=None):
    proc = subprocess.run([str(elf), mode, str(root), *arguments], capture_output=True, text=True,
                          env=os.environ | (environment or {}), timeout=15)
    row = dict(mode=mode, arguments=list(arguments), expected=expected, code=proc.returncode,
               stdout=proc.stdout.splitlines(), stderr=proc.stderr.splitlines())
    case["processes"].append(row)
    assert proc.returncode == expected, row
    return row


def journal(root):
    wal = root / "store/state.wal"
    blob = wal.read_bytes()
    assert blob[:8] == b"NZSTATE1"
    p = 8
    frames = []
    while p < len(blob):
        length, complement, checksum = struct.unpack_from("<QQI",blob,p)
        assert (length ^ complement) == (1<<64)-1
        data = blob[p+20:p+20+length]
        assert len(data) == length and crc32(data) == checksum
        frames.append({"bytes":length,"crc32":checksum})
        p += 20+length
    return {"wal_sha256":sha(wal),"frames":frames}


for mode in ["initial","renew","checkpoint-before","checkpoint-after"]:
    case = {"resource":mode,"processes":[]}
    with TemporaryDirectory(dir=args.data) as tmp:
        root = Path(tmp)
        invoke(case, root, "resource-seed", [mode])
        invoke(case, root, "lease-check")
        case["before_open"] = journal(root)
        expect_failure = mode in ("renew","checkpoint-before")
        observed = invoke(case, root, "resource-open", expected=3 if expect_failure else 0)
        assert "DECODE acquired" in observed["stdout"]
        if expect_failure:
            assert any("WouldBlock" in line for line in observed["stdout"])
            assert any("InvalidData" in line for line in observed["stderr"])
        assert journal(root) == case["before_open"]
        invoke(case, root, "lease-check")
        receipt["cases"].append(case)


for stage in ("before-temp-sync","before-rename","before-directory-sync","before-data-sync","after-data-sync"):
    for action in ("kill","eio"):
        case = {"stage":stage,"action":action,"processes":[]}
        with TemporaryDirectory(dir=args.data) as tmp:
            root = Path(tmp)
            invoke(case, root, "seed")
            case["before"] = journal(root)
            mode = "append" if "data-sync" in stage else "checkpoint"
            result = invoke(case, root, "operate", [mode], expected=-9 if action=="kill" else 0,
                            environment={"V42_ROOT":str(root),"LD_PRELOAD":str(shim),
                                         "V42_STAGE":stage,"V42_ACTION":action})
            assert any(f"GATE {stage} action={action}" == line for line in result["stderr"])
            assert "OP ACK" not in result["stdout"]
            if action=="eio":
                assert any("poison refused" in line for line in result["stdout"])
            case["after"] = journal(root)
            if mode == "checkpoint":
                expected_frames = 1 if stage=="before-directory-sync" else 2
                assert len(case["after"]["frames"]) == expected_frames
            invoke(case, root, "verify", ["6" if mode=="append" else "5"])
            receipt["cases"].append(case)

args.output.write_text(json.dumps(receipt, indent=2)+"\n")
print(f"{len(receipt['cases'])} cases met their oracles (includes two reproducible reopen failures)")
