#!/usr/bin/env python3
"""Materialize benchmark-only source variants; never edits production sources.

Historical inputs are fixed Git blobs. The candidate is the current working
tree. Generated hashes make that distinction explicit. Run before cargo build;
generated files are excluded from Git and can always be reproduced.
"""

import hashlib
import json
from pathlib import Path
import subprocess


ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
GENERATED = HERE / "bench" / "generated"
BASELINE = "306d40af3cbf2fa591ddc7735064078ce2000903"
PRIOR = "fea801e0e62a8936300f9520768d37836c7986ab"
VARIANTS = ("baseline", "lazy", "writev", "prior", "candidate")


def historical(revision, path):
    return subprocess.check_output(["git", "show", f"{revision}:{path}"], cwd=ROOT)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def replace_once(text, before, after):
    assert text.count(before) == 1, (before, text.count(before))
    return text.replace(before, after, 1)


def instrumentation(name, data):
    text = data.decode()
    if name == "store.rs":
        text = replace_once(
            text,
            "use std::collections::hash_map::RandomState;",
            '#[cfg(not(feature = "fixed-hash"))]\n'
            "use std::collections::hash_map::RandomState;\n"
            '#[cfg(feature = "fixed-hash")]\n'
            "type RandomState = std::hash::BuildHasherDefault<std::collections::hash_map::DefaultHasher>;",
        )
        text = replace_once(
            text,
            "    #[inline]\n    fn shard_for(&self, hash: u64) -> usize {",
            "    // Benchmark-only observer; called outside measured operations.\n"
            "    pub(crate) fn __research_shard<Q: Hash + ?Sized>(&self, key: &Q) -> usize {\n"
            "        self.shard_for(self.hash_builder.hash_one(key))\n"
            "    }\n\n"
            "    #[inline]\n    fn shard_for(&self, hash: u64) -> usize {",
        )
    elif name == "durable.rs":
        text = replace_once(
            text,
            "    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {",
            "    // Benchmark-only observer; not part of the production API.\n"
            "    #[doc(hidden)]\n"
            "    pub fn __research_shard<Q: Hash + ?Sized>(&self, key: &Q) -> usize {\n"
            "        self.inner.__research_shard(key)\n"
            "    }\n\n"
            "    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {",
        )
    return text.encode()


def main():
    GENERATED.mkdir(parents=True, exist_ok=True)
    receipt = {
        "schema": 1,
        "baseline_commit": BASELINE,
        "prior_commit": PRIOR,
        "generator_sha256": sha(Path(__file__).read_bytes()),
        "benchmark_only_changes": [
            "Optional fixed-hash feature uses BuildHasherDefault<DefaultHasher> in every Nazo variant.",
            "Default build preserves each store's ordinary independently keyed RandomState.",
            "Read-only key-to-shard observer is called outside all timed operation intervals.",
        ],
        "variants": {},
    }
    names = subprocess.check_output(
        ["git", "ls-tree", "-r", "--name-only", PRIOR, "src"], cwd=ROOT, text=True
    ).splitlines()
    assert names and all(path.endswith(".rs") for path in names)
    for variant in VARIANTS:
        output = GENERATED / variant
        (output / "src").mkdir(parents=True, exist_ok=True)
        inputs = {}
        selected = names if variant != "candidate" else sorted(
            str(path.relative_to(ROOT)) for path in (ROOT / "src").rglob("*.rs")
        )
        for path in selected:
            revision = BASELINE if variant in ("baseline", "lazy", "writev") else PRIOR
            if variant == "lazy" and path == "src/durable.rs":
                revision = PRIOR
            elif variant == "writev" and path == "src/journal.rs":
                revision = PRIOR
            if variant == "candidate":
                data = (ROOT / path).read_bytes()
                origin = "working-tree"
            else:
                data = historical(revision, path)
                origin = revision
            generated = instrumentation(Path(path).name, data)
            destination = output / path
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(generated)
            inputs[path] = {"origin": origin, "input_sha256": sha(data),
                            "generated_sha256": sha(generated)}
        manifest = historical(PRIOR, "Cargo.toml").decode()
        manifest = replace_once(manifest, 'name = "nazo-state"',
                                f'name = "nazo-regression-{variant}"')
        manifest = manifest.replace('readme = "README.md"\n', "")
        # Generated packages are members of the enclosing benchmark workspace.
        manifest = manifest.split("[workspace]", 1)[0]
        manifest = replace_once(manifest, "[features]\n", "[features]\nfixed-hash = []\n")
        (output / "Cargo.toml").write_text(manifest)
        inputs["Cargo.toml"] = {"origin": PRIOR, "generated_sha256": sha(manifest.encode())}
        receipt["variants"][variant] = inputs
    (GENERATED / "sources.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({"generated": list(VARIANTS), "receipt": str(GENERATED / "sources.json")}))


if __name__ == "__main__":
    main()
