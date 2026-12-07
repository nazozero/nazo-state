"""Materialize the same consumers in two disposable checkouts of the project."""
from pathlib import Path
import argparse
import shutil

ROOT = Path(__file__).resolve().parents[2]


def replace(source, old, new):
    if source.count(old) != 1:
        raise ValueError(f"upstream benchmark changed: {old!r}")
    return source.replace(old, new)


def prepare(checkout):
    examples = checkout / "examples"
    pair = (ROOT / "research/full-path-after-138/memory.rs").read_text()
    pair = replace(pair, "let keys: [_; 8] = std::array::from_fn(|_| key());", """let mut keys: [_; 2] = std::array::from_fn(|_| key());
            if mode == "mixed" && keys[0][0] & 1 == 0 { keys[0][7] = 1; }
            if mode == "duplicate" { keys[1] = keys[0]; }""")
    pair = pair.replace("u64::from_le_bytes(v.unwrap().try_into().unwrap())",
                        "v.map(|b| u64::from_le_bytes(b.try_into().unwrap())).unwrap_or(0)")
    pair = replace(pair, '"batch" | "batch-ttl" | "single"', '"batch" | "batch-ttl" | "single" | "mixed" | "duplicate"')

    sweep = (ROOT / "research/path-decoupling/controlled-read/bench.rs").read_text()
    sweep = replace(sweep, "fn main() {", """fn long_key(i:u64) -> [u8;24] {
    let mut k = [0x71;24]; k[..8].copy_from_slice(&i.to_be_bytes()); k
}
fn main() {""")
    sweep = replace(sweep, 'db.set(&i.to_be_bytes(), b"v");', 'db.set(&long_key(i), b"v");')
    sweep = replace(sweep, "db.read(&probe,", "db.read(&long_key(u64::from_be_bytes(probe)),")

    overlap = (ROOT / "research/type-aware-costs/overlap.rs").read_text()
    overlap = replace(overlap, "fn seed(db:", """fn key(k: u64) -> Vec<u8> {
    let mut b=k.to_le_bytes().to_vec(); if k % 4096 != 0 { b.resize(24,0x71); } b
}
fn seed(db:""")
    overlap = replace(overlap, "k.to_le_bytes().to_vec(), val(k)", "key(k), val(k)")
    overlap = overlap.replace("&k.to_le_bytes()", "&key(k)")
    for name, source in [("pair_million", pair), ("mixed_expiry", sweep), ("mixed_cp", overlap)]:
        (examples / f"{name}.rs").write_text(source)
    shutil.copyfile(ROOT / "research/full-path-after-137/continuation/embedded/probe.rs",
                    examples / "pair_hot.rs")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("checkouts", type=Path, nargs="+")
    for checkout in parser.parse_args().checkouts:
        prepare(checkout.resolve())
