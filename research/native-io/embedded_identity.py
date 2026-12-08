"""Compare default-feature embedding from two revisions at the same absolute build path."""
import argparse
import hashlib
import os
import shutil
import subprocess
import tempfile
from pathlib import Path


HOST = """use nazo_state::NazoState;
use std::hint::black_box;

fn main() {
    let db = NazoState::new();
    let store = db.bytes("work");
    let keys: Vec<_> = (0..1024u64).map(u64::to_le_bytes).collect();
    for key in &keys {
        store.set(key, key);
    }
    for i in 0..1_048_576usize {
        let key = &keys[(i * 101) % keys.len()];
        assert!(store.read(key, |value| black_box(value) == Some(key.as_slice())));
    }
}
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    args = parser.parse_args()
    env = {**os.environ, "CARGO_PROFILE_RELEASE_DEBUG": "0", "CARGO_INCREMENTAL": "0"}
    with tempfile.TemporaryDirectory() as name:
        tmp = Path(name)
        root = tmp / "source"
        target = tmp / "target"
        subprocess.run(["git", "clone", "-q", "--shared", "--no-checkout", args.root, root], check=True)
        hashes = []
        for rev in ("14851df222f968d3a28d2e65f2cdbf646b3de6f4", "9adddd0c39ce608e2e2b90dc70ddbcd242be2580"):
            subprocess.run(["git", "checkout", "-q", "-f", "--detach", rev], cwd=root, check=True)
            (root / "examples/embedded_identity.rs").write_text(HOST, encoding="utf8")
            if target.exists():
                shutil.rmtree(target)
            subprocess.run(["cargo", "build", "--locked", "--release", "--target-dir", target,
                            "-p", "nazo-state", "--no-default-features", "--example", "embedded_identity"],
                           cwd=root, env=env, check=True)
            binary = target / "release/examples" / ("embedded_identity.exe" if os.name == "nt" else "embedded_identity")
            subprocess.run([binary], check=True)
            digest = hashlib.sha256(binary.read_bytes()).hexdigest()
            hashes.append(digest)
            print(rev, digest, flush=True)
        print("byte_identical =", hashes[0] == hashes[1], flush=True)


if __name__ == "__main__":
    main()
