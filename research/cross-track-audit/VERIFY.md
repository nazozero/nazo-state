# Portable recovery and verification

This is an executable recovery guide for the audit in Issue #21. It separates
independent mathematical checks, arithmetic recomputation of retained data,
new Rust constructions, and same-source certificate replay. None of the
commands below runs an original timing benchmark or an unfinished search.

Read `CONTRACT.md`, `RESUME.md`, `evidence/frozen.json`, and the relevant proof
before interpreting a successful execution. In particular, #19 remains
unfinished at `1b5bcdfc0eb781f31b51ea8292c8fd1b339af120`. Do not inspect its
researcher's live workspace, update its Issue, replace that SHA with its branch
head, or run the old H=5 search as part of this verification.

## 1. What the evidence levels mean

| Evidence category | What is actually checked | What it does not establish |
|---|---|---|
| Fixed source identity | Git commits, archived files, and retained SHA-256 bindings | Correctness merely because a file has a hash |
| Independent finite mathematics | Separately written enumerators, decision-tree oracles, invariants and negative controls | An arbitrary-size theorem by enumeration alone, Rust weak-memory safety, or a proof-kernel formalization |
| New Rust constructions | Exact Rust 1.100.0 / Edition 2024; sequential assertions and independent mathematical comparisons | Concurrent publication, arbitrary-key integration, persistence, or engine speed |
| Retained-data recomputation | Reconstruct digests, operation counts, quantiles, medians and source provenance from existing records | A repeated hardware measurement, physical isolation, causal performance attribution, or missing lifecycle timers |
| Same-source certificate replay | Rebuild original finite Rust checkers and require exact original stdout; separately verify saved RUP reasons | Independent rederivation of every original algorithm, or a complete UNSAT proof from redundant-cut checks |
| Primary-source / formal-endpoint review | The recorded papers, repository endpoints, hypotheses and provenance in `sources/` | A local Lean rebuild, a checked import closure, or local execution of `#print axioms` |

The audit did **not** locally rebuild the large 2026 Lean developments, replay
the complete native Varisat proof formats, or certify #19's H=5 negative search.
Those are explicit unperformed gates, not successful tests hidden behind a
source citation. The parameterized mathematical arguments are in the proof
documents and have been reviewed separately from their finite controls.

## 2. Select the audit checkout and create separate outputs

Prerequisites are Bash, Git, a `tar` command, Python **3.10 or newer**, and a
working system linker for Rust. Every Python checker below uses only the
standard library; the three new Rust programs and nine original certificate
programs are standalone standard-library builds. No benchmark dependencies or
third-party Python packages are required for these commands.

For a new checkout, the published audit branch is a discovery entry point:

```bash
git clone --branch research/cross-track-audit-20261129 \
  https://github.com/nazozero/nazo-state.git nazo-state-audit
cd nazo-state-audit
```

For an exact historical audit reproduction, select the specific audit commit
recorded by Issue #21 in this **own checkout** first. A branch name alone is
not an immutable checkpoint. Record the selected commit in the following
setup. All remaining blocks assume the same Bash session and can be run from
any directory after these variables are exported.

```bash
set -euo pipefail

AUDIT_REPO="$(git rev-parse --show-toplevel)"
AUDIT_DIR="$AUDIT_REPO/research/cross-track-audit"
AUDIT_RECOVERY="$(mktemp -d "${TMPDIR:-/tmp}/nazo-cross-audit.XXXXXX")"
AUDIT_FROZEN="$AUDIT_RECOVERY/frozen"
AUDIT_OUT="$AUDIT_RECOVERY/results"
AUDIT_BIN="$AUDIT_RECOVERY/bin"
export AUDIT_REPO AUDIT_DIR AUDIT_RECOVERY AUDIT_FROZEN AUDIT_OUT AUDIT_BIN
mkdir -p "$AUDIT_FROZEN" "$AUDIT_OUT" "$AUDIT_BIN"

git -C "$AUDIT_REPO" rev-parse HEAD > "$AUDIT_OUT/audit-checkpoint.txt"
git -C "$AUDIT_REPO" status --porcelain > "$AUDIT_OUT/checkout-status.txt"
python3 - <<'PY'
import os, platform, sys
from pathlib import Path
assert sys.version_info >= (3, 10), sys.version
out = Path(os.environ["AUDIT_OUT"])
(out / "python-environment.txt").write_text(sys.version + "\n" + platform.platform() + "\n")
print("Recovery directory:", os.environ["AUDIT_RECOVERY"])
PY
```

The recovery directory is disposable working storage. Preserve its receipts
and the selected source commit in a new checkpoint before long work or handoff.
Do not replace the already accepted JSON files in this repository with new
outputs. The original manifests contain historical absolute paths; these are
provenance, **not paths to reuse on another machine**.

## 3. Recover all eight fixed archives

`evidence/frozen.json` is the authoritative list. The extraction uses each
entry's `issue`, full `sha`, and `path`; its old `archive_root` is ignored.
These are full repository archives because some checkers need repository-
relative source paths, not just the named research subtree.

```bash
python3 - <<'PY'
import json, os, subprocess
from pathlib import Path

repo = Path(os.environ["AUDIT_REPO"])
audit = Path(os.environ["AUDIT_DIR"])
frozen = Path(os.environ["AUDIT_FROZEN"])
recovery = Path(os.environ["AUDIT_RECOVERY"])
entries = json.loads((audit / "evidence/frozen.json").read_text())
assert {e["issue"] for e in entries} == {2, 3, 4, 5, 16, 17, 18, 19}
assert next(e["sha"] for e in entries if e["issue"] == 19) == \
       "1b5bcdfc0eb781f31b51ea8292c8fd1b339af120"

bindings = []
for entry in entries:
    sha = entry["sha"]
    present = subprocess.run(
        ["git", "-C", str(repo), "cat-file", "-e", sha + "^{commit}"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if present.returncode:
        subprocess.run(["git", "-C", str(repo), "fetch", "--no-tags", "origin", sha], check=True)
    observed = subprocess.check_output(
        ["git", "-C", str(repo), "rev-parse", sha + "^{commit}"], text=True).strip()
    assert observed == sha
    destination = frozen / str(entry["issue"])
    destination.mkdir(exist_ok=False)
    archive = recovery / ("frozen-" + str(entry["issue"]) + ".tar")
    subprocess.run(["git", "-C", str(repo), "archive", "--format=tar",
                    "--output=" + str(archive), sha], check=True)
    subprocess.run(["tar", "-xf", str(archive), "-C", str(destination)], check=True)
    assert (destination / entry["path"]).is_dir()
    bindings.append({"issue": entry["issue"], "sha": sha,
                     "path": entry["path"], "restored_root": str(destination)})
(Path(os.environ["AUDIT_OUT"]) / "restored-archives.json").write_text(
    json.dumps(bindings, indent=2) + "\n")
print("Restored fixed archives:", len(bindings))
PY

chmod -R a-w "$AUDIT_FROZEN"
```

If a server refuses a fetch by commit ID, obtain the published ref containing
that commit in this checkout and repeat the exact `rev-parse` check. Do not
substitute a newer commit to make recovery proceed. A missing object is an
unresolved evidence-recovery issue, not a scientific counterexample.

The resulting input roots are:

| Issue | Input subtree below `$AUDIT_FROZEN` |
|---|---|
| #2 | `2/research/concurrency` |
| #3 | `3/research/data-layout` |
| #4 | `4/research/independent-state-model` |
| #5 | `5/research/spacetime` |
| #16 | `16/research/round2-math-foundations` |
| #17 | `17/research/math-physics-round2` |
| #18 | `18/research/number-theory-algebra` |
| #19 | `19/research/round2-complexity` |

### Recover older source objects used by measurement manifests

`lifecycle/audit_numbers.py` verifies measurement-source hashes using `git show`
in `--repo`. An archive has no Git object database. Fetch the six manifests'
referenced source commits into the **audit checkout**, if they are not already
present. This does not run those sources or alter any archived file.

```bash
python3 - <<'PY'
import json, os, subprocess
from pathlib import Path
repo = Path(os.environ["AUDIT_REPO"])
frozen = Path(os.environ["AUDIT_FROZEN"])
references = [
    ("2/research/concurrency/results/matrix-1/environment.json", "research_commit"),
    ("2/research/concurrency/results/matrix-2/environment.json", "research_commit"),
    ("4/research/independent-state-model/results/round1/environment.json", "source_sha"),
    ("4/research/independent-state-model/results/round2/environment.json", "source_sha"),
    ("17/research/math-physics-round2/results/initial/manifest.json", "source_commit"),
    ("17/research/math-physics-round2/results/strengthened/manifest.json", "source_commit"),
]
commits = sorted({json.loads((frozen / path).read_text())[key] for path, key in references})
for sha in commits:
    present = subprocess.run(
        ["git", "-C", str(repo), "cat-file", "-e", sha + "^{commit}"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if present.returncode:
        subprocess.run(["git", "-C", str(repo), "fetch", "--no-tags", "origin", sha], check=True)
    assert subprocess.check_output(
        ["git", "-C", str(repo), "rev-parse", sha + "^{commit}"], text=True).strip() == sha
(Path(os.environ["AUDIT_OUT"]) / "measurement-source-commits.json").write_text(
    json.dumps(commits, indent=2) + "\n")
print("Measurement source commits available:", len(commits))
PY
```

## 4. Quick mathematical checks: no retained timing input required

These are bounded exact computations, not performance measurements. Run the
actual script interfaces below; scripts without CLI options emit their full
receipt on stdout, while the two lifecycle models require `--out`.

```bash
python3 "$AUDIT_DIR/encoding/verify_encoding.py" \
  > "$AUDIT_OUT/verification.json"
python3 "$AUDIT_DIR/encoding/verify_adaptive_decoder.py" \
  > "$AUDIT_OUT/adaptive-decoder-verification.json"
python3 "$AUDIT_DIR/lifecycle/check_connections.py" \
  --out "$AUDIT_OUT/connection-checks.json" \
  > "$AUDIT_OUT/connection-checks-summary.json"
python3 "$AUDIT_DIR/lifecycle/check_path_boundary.py" \
  --out "$AUDIT_OUT/path-boundary-checks.json" \
  > "$AUDIT_OUT/path-boundary-checks-summary.json"
python3 "$AUDIT_DIR/lifecycle/check_cross_proofs.py" \
  > "$AUDIT_OUT/cross-proof-checks.json"
python3 "$AUDIT_DIR/complexity/verify_model_frozen.py" \
  > "$AUDIT_OUT/frozen-model-checks.json"
python3 "$AUDIT_DIR/sources/verify_online_chain_witness.py" \
  > "$AUDIT_OUT/online-chain-witness.json"
python3 "$AUDIT_DIR/sources/verify_representation_interfaces.py" \
  > "$AUDIT_OUT/representation-interfaces.json"
python3 "$AUDIT_DIR/sources/verify_marked_graver.py" \
  > "$AUDIT_OUT/marked-graver.json"
```

| Script | Independent check | Accepted reference receipt |
|---|---|---|
| `encoding/verify_encoding.py` | Row-support rigidity, repair support, tree algebra and scope-negative controls | `encoding/verification.json` |
| `encoding/verify_adaptive_decoder.py` | Exact decision-tree optimum versus q enumeration; zero/parallel/promise controls | `encoding/adaptive-decoder-verification.json` |
| `lifecycle/check_connections.py` | 5,231 finite posets / 101,658 ideals; 11 migration cases and two negative variants | `lifecycle/connection-checks.json` |
| `lifecycle/check_path_boundary.py` | Path subsets, ordered-prefix boundary and two publication-gap controls | `lifecycle/path-boundary-checks.json` |
| `lifecycle/check_cross_proofs.py` | Separate rigidity/adaptivity checks; 2,502,739 original two-ended partial states; marked-update control | `lifecycle/cross-proof-checks.json` |
| `complexity/verify_model_frozen.py` | Set-based RIR coefficients, J(6,3) coloring/cover and partial-parity ghost | `complexity/frozen-model-checks.json` |
| `sources/verify_online_chain_witness.py` | Both branches of the width-two online-chain adversary | `sources/online-chain-witness.json` |
| `sources/verify_representation_interfaces.py` | Static-surjection failure, safety-game closure and structural-zero cycles | `sources/representation-interfaces.json` |
| `sources/verify_marked_graver.py` | 807 old/request/target cases plus identity-chain and changed-box controls | `sources/marked-graver.json` |

`verify_model_frozen.py` is self-contained despite its name: it checks the
frozen mathematical claims using sets, without running #19's source. Its output
explicitly says `H5_weight2_UNSAT_verified: false`.

## 5. Exact Rust 1.100.0 / Edition 2024 builds

Select an installation belonging to this recovery environment. With rustup,
install the pinned toolchain if it is absent, then resolve the **direct**
compiler path. Do not use another researcher's toolchain/workspace paths from
historical manifests. Installation may require network access; if unavailable,
retain the outstanding Rust gate instead of substituting another release.

```bash
rustup toolchain install 1.100.0 --profile minimal
AUDIT_RUSTC="$(rustup which --toolchain 1.100.0 rustc)"
export AUDIT_RUSTC
"$AUDIT_RUSTC" -Vv > "$AUDIT_OUT/rustc-version.txt"

python3 - <<'PY'
import hashlib, json, os
from pathlib import Path
out = Path(os.environ["AUDIT_OUT"])
text = (out / "rustc-version.txt").read_text()
fields = dict(line.split(": ", 1) for line in text.splitlines()[1:] if ": " in line)
assert fields["release"] == "1.100.0"
assert fields["commit-hash"] == "0ef1bc386059596dada8fb65b50425aab2ea637a"
assert fields["commit-date"] == "2026-11-09"
assert fields["LLVM version"] == "23.1.5"
compiler = Path(os.environ["AUDIT_RUSTC"])
(out / "compiler-identity.json").write_text(json.dumps({
    "compiler_path": str(compiler), "compiler_verbose": text, "edition": "2024",
    "compiler_binary_sha256": hashlib.sha256(compiler.read_bytes()).hexdigest()
}, indent=2) + "\n")
print("Pinned Rust compiler identity checked")
PY
```

If rustup is unavailable but this environment already has the exact compiler,
set `AUDIT_RUSTC` to that direct binary instead of the first two commands, then
perform the same identity check. Do **not** append `+1.100.0` to a direct binary:
that syntax is a rustup-shim selector, not a rustc argument. A different host
target can change binary hashes and `usize`/Vec-header bytes; record those
differences instead of claiming a byte-identical host reproduction.

### Original two-ended tree and separate ordered tree

```bash
"$AUDIT_RUSTC" --edition=2024 -D warnings -C opt-level=2 \
  "$AUDIT_DIR/encoding/tree_locator.rs" -o "$AUDIT_BIN/tree-locator"
"$AUDIT_BIN/tree-locator" > "$AUDIT_OUT/tree-locator-results.json"

"$AUDIT_RUSTC" --edition=2024 -D warnings -C opt-level=1 --test \
  "$AUDIT_DIR/encoding/tree_locator.rs" -o "$AUDIT_BIN/tree-locator-tests"
"$AUDIT_BIN/tree-locator-tests" > "$AUDIT_OUT/tree-locator-tests.txt"

"$AUDIT_RUSTC" --edition=2024 -D warnings -C opt-level=2 \
  "$AUDIT_DIR/encoding/ordered_tree_locator.rs" -o "$AUDIT_BIN/ordered-tree-locator"
"$AUDIT_BIN/ordered-tree-locator" > "$AUDIT_OUT/ordered-tree-results.json"
```

The original program checks completed swaps/restorations for every permutation
at `n=3..8`. Its two unit tests also exercise a nonzero fixed affine offset and
an equal-label swap. The ordered program performs its own affine/equal-label
controls in `main` and checks every written prefix. It is not a separate Cargo
test suite; the actual entry point above runs those assertions.

References are `encoding/construction-manifest.json`,
`encoding/ordered-construction-manifest.json`, and their named output files.
Preserve both sources and receipts. The original traversal's residual support
is at most four with constant path scratch; the ordered one has support at most
two and charged temporary paths. Neither is a concurrent publication protocol.

### Fixed-code minimum-cut decoder

```bash
"$AUDIT_RUSTC" --edition=2024 -D warnings -C opt-level=2 \
  "$AUDIT_DIR/complexity/graphic_decoder.rs" -o "$AUDIT_BIN/graphic-decoder"
python3 "$AUDIT_DIR/complexity/verify_graphic_decoder.py" \
  "$AUDIT_BIN/graphic-decoder" "$AUDIT_OUT/graphic-decoder-checks.json" \
  > "$AUDIT_OUT/graphic-decoder-summary.json"
```

The verifier takes **two positional arguments**: the executable and full output
JSON path. It supplies line-protocol inputs to Rust and independently enumerates
q to check minimum cost and the returned coefficients. It includes 39,871
exhaustive unit-cost cases plus seeded weighted/parallel controls. It does not
search for an encoding G or finish #19's H=5 question. The accepted identities
and output are in `complexity/graphic-manifest.json` and
`complexity/graphic-decoder-checks.json`. The dense verifier's complexity is
distinguished from a sparse algorithm in `complexity/GRAPHIC_DECODER.md`.

## 6. Independent frozen witnesses and retained-data recomputation

Perform archive recovery first. These commands read immutable inputs and write
new receipts; they neither invoke the old measurement binaries nor resample
hardware timings. `verify_frozen.py` mixes independent finite algebra checks
with arithmetic on #3/#18's stored measurements, so its full receipt records
both categories.

```bash
python3 "$AUDIT_DIR/encoding/verify_anchor_witnesses.py" "$AUDIT_FROZEN" \
  > "$AUDIT_OUT/anchor-verification.json"
python3 "$AUDIT_DIR/encoding/verify_frozen.py" "$AUDIT_FROZEN" \
  > "$AUDIT_OUT/frozen-verification.json"

python3 "$AUDIT_DIR/lifecycle/audit_numbers.py" \
  --frozen "$AUDIT_FROZEN" --repo "$AUDIT_REPO" \
  --out "$AUDIT_OUT/numerical-audit.json" \
  > "$AUDIT_OUT/numerical-audit-summary.json"

python3 "$AUDIT_DIR/complexity/verify_screen.py" \
  "$AUDIT_FROZEN/19" "$AUDIT_OUT/numeric-audit.json" \
  > "$AUDIT_OUT/numeric-audit-summary.json"
```

The final script's first argument is the **archived repository root**
`$AUDIT_FROZEN/19`, not `19/research/round2-complexity` and not the common
`$AUDIT_FROZEN` parent. The distinction follows its actual CLI and path logic.

| Script | Input and scope | Accepted reference |
|---|---|---|
| `encoding/verify_anchor_witnesses.py` | #16's `results/origin/anchors/m4-u2-d0.json` and `m4-u3-d1.json`; independent complete positive-witness closure | `encoding/anchor-verification.json` |
| `encoding/verify_frozen.py` | #3 K4 witness, numeric CSVs; #18 algebra/value digests and measurement manifests/CSVs | `encoding/frozen-verification.json` |
| `lifecycle/audit_numbers.py` | #2 336 rows, #4 3,036 timed rows, #5 1,150 rows, #17 651 rows and 663,564 retained latency samples; 30 Git source-hash bindings | `lifecycle/numerical-audit.json` |
| `complexity/verify_screen.py` | Frozen #19's `build-screen.json`, `screen.manifest.json`, `screen.jsonl`, `screen.samples.jsonl` and bound sources; 228 rows / 933,888 samples | `complexity/numeric-audit.json` |

The lifecycle checker distinguishes active, active+drain and recorded
setup-inclusive sums. Missing constructor/destructor/recovery fields are not
assigned zero. The #19 checker reconstructs the recorded reference traces and
checks checksums, sample quantiles and descriptive groups; it never executes
the original `screen` binary. Source review of that checker is separately
documented in `sources/NUMERIC_CHECKER_REVIEW.md`.

## 7. Optional same-source certificate replay

This is deliberately a separate evidence level. Nine frozen standard-library
Rust programs are rebuilt and their stdout must match the saved outputs byte
for byte. The RUP component independently checks the reasons for 145 redundant
cuts and rejects three corrupted reason controls. That is not a complete
UNSAT certificate for the unconstrained model.

The actual replay script writes binaries beside its own `__file__`. Copy the
unchanged script into the recovery directory before executing it, so neither
the accepted audit directory nor the frozen inputs receive build products.

```bash
mkdir -p "$AUDIT_RECOVERY/replay-script"
cp "$AUDIT_DIR/encoding/replay_certificates.py" \
  "$AUDIT_RECOVERY/replay-script/replay_certificates.py"
python3 "$AUDIT_RECOVERY/replay-script/replay_certificates.py" \
  "$AUDIT_FROZEN" "$AUDIT_RUSTC" \
  > "$AUDIT_OUT/certificate-replay.json"
```

The script takes exactly `frozen-root` and `direct-rustc-path` as positional
arguments and internally compiles with `--edition=2024 -C opt-level=1`.
Its nine cases are:

| Track | Source below its frozen research subtree | Expected output below the same subtree |
|---|---|---|
| #18 | `review/sparse_boundary_check.rs` | `results/sparse-boundary.json` |
| #18 | `review/sparse_repair_check.rs` | `results/sparse-repair.json` |
| #16 | `prototype/src/moment_audit.rs` | `results/moment-audit.json` |
| #16 | `prototype/src/allocator_audit.rs` | `results/allocator-audit.csv`; stderr `results/allocator-audit.txt` |
| #16 | `prototype/src/permutation_audit.rs` | `results/origin/permutation-relaxation.json` |
| #16 | `reviews/homogeneous/homogeneous_core_audit.rs` | `reviews/homogeneous/homogeneous-core-results.json` |
| #16 | `reviews/homogeneous/three_full_center_audit.rs` | `reviews/homogeneous/three-full-center-results.json` |
| #16 | `reviews/homogeneous/rank-star-independent.rs` | `reviews/homogeneous/rank-star-independent-results.json` |
| #16 | `reviews/rank-theorem/final_rank_collision_audit.rs` | `reviews/rank-theorem/final-rank-collision-results.json` |

The RUP input is #16's `reviews/rank-cuts/preflight-raw.tar.xz`, read directly
from the archive without extracting into the frozen tree. The accepted receipt
is `encoding/certificate-replay.json`. Build/run commands have a 45-second
timeout per case in the existing script. A timeout on another host is an
incomplete replay; it is not an UNSAT verdict or a mathematical disproof.
Record such a failure before changing any recovery-only timeout, and preserve
the changed script hash if an explicitly documented retry is needed.

## 8. Compare receipts and preserve the next checkpoint

Every command exits nonzero on a failed assertion or subprocess failure.
Preserve stderr and the partial output when a check fails; do not overwrite
accepted evidence or classify an infrastructure failure as a theorem failure.
Some scripts print only a summary to stdout while writing the complete receipt
to the supplied output path. The command blocks above retain both separately.

For a successful run, compare the new receipt with the reference named in the
tables. First check that the source/input hashes identify the intended versions,
then compare the mathematical counts, witnesses and negative controls. A later
proof-document edit can intentionally change `check_cross_proofs.py`'s recorded
document hashes; it must be explained, not silently normalized away. Compiler
paths, host-specific header sizes and binary hashes may differ across hosts;
they are provenance/accounting fields, not permission to ignore changed
mathematical output. The certificate replayer itself enforces exact original
stdout for its nine cases.

The manifest roles are:

| Manifest | Binding |
|---|---|
| `evidence/frozen.json` | Eight immutable research commit/subtree identities |
| `encoding/input-manifest.json` | Exact proof-critical frozen file hashes and declared reading/verification coverage |
| `encoding/construction-manifest.json` | Original tree source, compiler, commands and accepted results |
| `encoding/ordered-construction-manifest.json` | Separate ordered source and results; original source preserved |
| `encoding/delivery-manifest.json` | Encoding sub-audit deliverable file identities at its delivery checkpoint |
| `complexity/graphic-manifest.json` | Fixed-code Rust decoder, independent oracle and accepted results |
| `sources/SOURCE_PROVENANCE.json` | External mathematical source identities and explicit coverage limits |

Record the generated receipt hashes without changing their content:

```bash
python3 - <<'PY'
import hashlib, json, os
from pathlib import Path
out = Path(os.environ["AUDIT_OUT"])
files = []
for path in sorted(out.iterdir()):
    if path.is_file() and path.name != "recovery-output-manifest.json":
        data = path.read_bytes()
        files.append({"path": path.name, "bytes": len(data),
                      "sha256": hashlib.sha256(data).hexdigest()})
(out / "recovery-output-manifest.json").write_text(json.dumps(files, indent=2) + "\n")
print("Recorded output files:", len(files))
print("Receipt directory:", out)
PY
```

Checkpoint these receipts with the selected audit commit, exact compiler
identity, failure notes, and next concrete action. Do not copy opaque binaries
or duplicate all original raw data into the audit just to claim durability;
their immutable source/input bindings remain the recovery entry points.

## 9. Explicit outstanding formal-rebuild gate

The commands here do not invoke Lean or Lake. The audit read selected primary
mathematical sources and formal endpoints; it did not establish a locally
reproducible dependency closure for every large 2026 claim. The exact scope and
unread/imported portions are recorded in `sources/MATHEMATICAL_SOURCE_AUDIT.md`,
`sources/SOURCE_PROVENANCE.json`, and `sources/SOURCE_SEARCH_LOG.md`.

A future formal-rebuild task must first freeze the external repository commit,
toolchain, dependency lock/closure, target theorem and intended interpretation;
build in its own environment; retain complete build logs and axiom output; and
separately review the translation from that theorem to the storage model.
No generic `lake build` command is presented as if this preparation had already
been completed. Successful finite checks in this guide neither complete that
gate nor elevate the unfinished #19 route into a final result.
