#!/usr/bin/env python3
"""Re-run the TTL regression against a temporary, single-read epoch protocol."""
import hashlib
import io
import subprocess
import tarfile
import tempfile
from pathlib import Path

REFERENCE = "34057df73f15950b79845f9913d366b32d14efe2"
CASE = "tests::ttl_observation_across_epoch_switch_retries_before_the_callback"
REPO = Path(__file__).resolve().parents[3]
RESEARCH = Path("research/epoch-image")

STABLE_SAMPLE = """        loop {
            let epoch = self.epoch.load(Ordering::Acquire);
            let now = clock();
            if self.epoch.load(Ordering::Acquire) == epoch {
                return (epoch, now);
            }
        }"""
SINGLE_SAMPLE = """        let epoch = self.epoch.load(Ordering::Acquire);
        let now = clock();
        (epoch, now)"""


def main():
    archive = subprocess.check_output([
        "git", "-C", REPO, "archive", REFERENCE, "Cargo.toml", "Cargo.lock",
        "src", "crates", RESEARCH, "examples", "tests",
    ])
    with tempfile.TemporaryDirectory() as temp:
        tree = Path(temp)
        with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
            tar.extractall(tree, filter="data")
        image = tree / RESEARCH
        lib = image / "src/lib.rs"
        source = lib.read_text()
        if source.count(STABLE_SAMPLE) != 1:
            raise RuntimeError("expected exactly one stable-sample implementation")
        lib.write_text(source.replace(STABLE_SAMPLE, SINGLE_SAMPLE))
        print("candidate:", REFERENCE)
        print("temporary single-read lib.rs SHA256:", hashlib.sha256(lib.read_bytes()).hexdigest())
        run = subprocess.run(
            ["cargo", "test", "--locked", "--lib", CASE, "--", "--exact"],
            cwd=image, capture_output=True, text=True,
        )
        print(run.stdout.rstrip())
        if run.returncode != 101 or not all(text in run.stdout for text in (
            CASE + " ... FAILED", "left: Some([1])", "right: Some([0])",
            "0 passed; 1 failed",
        )):
            raise RuntimeError(f"expected the exact restored-marker regression; cargo stderr:\n{run.stderr}")
        print("single-read control reproduced the unexpected restored marker")


if __name__ == "__main__":
    main()
