#!/usr/bin/env python3
"""Reconstruct exact Store variants; optionally build both pinned public acceptance drivers."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import urllib.request

BASE = "af3f425c13d345e168eddb91dec60ee53baee237"
ERROR = "f65cb176e60cd5606b6dc28b0423d1c6422a6fa8"
DIRECT = "4842068432dce32514ca9ddf5b4f9d364fd854a9"
LAZY = "2e2dd3d9e9b04fa280e543924f0751f81a061ef5"
REVIEWED = "46ddc7ba67f33c03ac85a4b2b96e7930ac35e6b7"
PINS = {
    BASE: "42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053",
    ERROR: "0f1018bd55e54236e7c801525fba64e83c69344e3b292ee4c901b19072e970b3",
    DIRECT: "bacdc25ff3f26b81cfabc3b9359e7dcaae1f1bd2ed6223fbbfb7cc46269d26ac",
    LAZY: "08a7a773cfdcf80715d0385962c6bc7a077ed01e5281b3f614d3532dc18e503e",
    REVIEWED: "f0a06434f79b2bcf31ba13dc3f07dc88a058766e71fc257f6f1a84735f6ecef5",
}
COMBINED = {
    "D": "1c3186a8d2f8557e70fc499292ee94b3a393149a31babc0aa37efaeb45fa6867",
    "L": "0cb304d94d92d803e80dfda26a15e127b486d20771aa913e72bbf3ee0d269171",
    "DL": "efd3f062a27033f980435421afb53f2b95dac986dc147b0dcf63b8022914d46a",
}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def checked(data, expected):
    if sha(data) != expected:
        raise ValueError(f"SHA-256 mismatch: expected {expected}, observed {sha(data)}")
    return data


def source(repo, ref, cache):
    result = subprocess.run(["git", "-C", repo, "show", f"{ref}:src/store.rs"],
                            capture_output=True)
    if result.returncode == 0:
        data = result.stdout
    elif cache:
        data = (cache / f"{ref}.rs").read_bytes()
    else:
        url = f"https://raw.githubusercontent.com/nazozero/nazo-state/{ref}/src/store.rs"
        with urllib.request.urlopen(url, timeout=30) as response:
            data = response.read(65536)
    return checked(data, PINS[ref])


def prepare(repo, work, cache, reviewed):
    # The working checkout is never modified. Only small build inputs are extracted.
    marker = work / ".factor-reproduction"
    if work.is_dir() and any(work.iterdir()) and not marker.exists():
        raise ValueError(f"choose a fresh work directory, found other files at {work}")
    work.mkdir(parents=True, exist_ok=True)
    marker.touch()
    snapshot = work / "snapshot"
    names = subprocess.check_output(["git", "-C", repo, "ls-tree", "-r", "--name-only",
                                     BASE, "--", "Cargo.toml", "Cargo.lock", "README.md",
                                     "rust-toolchain.toml", "src", "tests", "acceptance"],
                                    text=True).splitlines()
    for name in names:
        if name.startswith("acceptance/") and not (
            name.endswith(".rs") or Path(name).name in ("Cargo.toml", "Cargo.lock")
        ):
            continue
        path = snapshot / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(subprocess.check_output(["git", "-C", repo, "show", f"{BASE}:{name}"]))

    stores = work / "sources"
    stores.mkdir(exist_ok=True)
    a, b = stores / "A.rs", stores / "pure-error.rs"
    a.write_bytes(source(repo, BASE, cache))
    b.write_bytes(source(repo, ERROR, cache))
    for label, ref in [("D", DIRECT), ("L", LAZY)]:
        raw = stores / f"upstream-{label}.rs"
        raw.write_bytes(source(repo, ref, cache))
        merged = subprocess.check_output(["git", "merge-file", "-p", raw, a, b])
        (stores / f"{label}.rs").write_bytes(checked(merged, COMBINED[label]))

    # The overlapping hunk combines direct guard positions with removal of eager now.
    # Prefer direct positions there; all nonconflicting lazy hunks are merged by Git.
    dl = subprocess.check_output(["git", "merge-file", "-p", "--ours",
                                  stores / "D.rs", b, stores / "L.rs"])
    eager = b"        let now = Instant::now();\n        let indices:"
    if dl.count(eager) != 1:
        raise ValueError("unexpected clock/guard merge hunk")
    dl = dl.replace(eager, b"        let indices:")
    (stores / "DL.rs").write_bytes(checked(dl, COMBINED["DL"]))
    (stores / "B.rs").write_bytes(source(repo, REVIEWED, cache) if reviewed else b.read_bytes())
    variants = ["A", "B", "D", "L", "DL"]
    receipt = {"base": BASE, "pure_error": ERROR, "direct": DIRECT, "lazy": LAZY,
               "B": REVIEWED if reviewed else ERROR,
               "src_store_sha256": {v: sha((stores / f"{v}.rs").read_bytes()) for v in variants}}
    (work / "sources.json").write_text(json.dumps(receipt, indent=2) + "\n")
    return snapshot, stores, variants


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--repo", required=True, type=Path, help="Git checkout containing af3f425")
    p.add_argument("--work", required=True, type=Path, help="fresh or previously prepared workspace")
    p.add_argument("--input-cache", type=Path, help="offline fallback, <full-commit>.rs files")
    p.add_argument("--reviewed", action="store_true",
                   help="build the measured B from reviewed 46ddc7ba (D/L/DL still use f65cb176)")
    p.add_argument("--prepare-only", action="store_true", help="verify source and exit before Cargo")
    args = p.parse_args()
    work = args.work.resolve()
    snapshot, stores, variants = prepare(args.repo.resolve(), work, args.input_cache, args.reviewed)
    print((work / "sources.json").read_text(), flush=True)
    if args.prepare_only:
        return
    elf = work / "elf"
    elf.mkdir(exist_ok=True)
    lines = []
    for variant in variants:
        shutil.copyfile(stores / f"{variant}.rs", snapshot / "src/store.rs")
        for name in ("src/lib.rs", "acceptance/closed/main.rs", "acceptance/open/main.rs"):
            (snapshot / name).touch()
        subprocess.run(["cargo", "+1.100.0", "build", "--offline", "--locked", "--release",
                        "--manifest-path", snapshot / "acceptance/Cargo.toml",
                        "--bin", "acceptance-closed", "--bin", "acceptance-open",
                        "--target-dir", work / "target"], check=True)
        for driver in ["closed", "open"]:
            result = elf / f"{variant}-{driver}"
            shutil.copy2(work / "target/release" / f"acceptance-{driver}", result)
            with result.open("rb") as f:
                digest = hashlib.file_digest(f, "sha256").hexdigest()
            lines.append(f"{digest}  {result.name}\n")
    (elf / "SHA256SUMS").write_text("".join(lines))


if __name__ == "__main__":
    main()
