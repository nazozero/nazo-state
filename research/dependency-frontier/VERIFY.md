# Portable verification and recovery

Select the **exact checkpoint SHA from Issue #29** in your own checkout of
`research/dependency-frontier-20261129`. The immutable parent is
`e4743a0748e783bebbd7746edddb78c878ee7ef4`. Read CONTRACT.md, RESUME.md and the
relevant proof before interpreting a successful finite check. Nothing here
runs another researcher's live search or changes the production engine.

## 1. Isolated setup

```bash
git clone --single-branch --branch research/dependency-frontier-20261129 \
  https://github.com/nazozero/nazo-state.git nazo-state-frontier
cd nazo-state-frontier
# Replace the placeholder with the exact SHA recorded by Issue #29.
git switch --detach THE_EXACT_ISSUE_29_CHECKPOINT_SHA
FRONTIER_REPO="$(git rev-parse --show-toplevel)"
FRONTIER_SRC="$FRONTIER_REPO/research/dependency-frontier"
FRONTIER_OUT="$(mktemp -d "${TMPDIR:-/tmp}/nazo-frontier-check.XXXXXX")"
export FRONTIER_REPO FRONTIER_SRC FRONTIER_OUT
mkdir -p "$FRONTIER_OUT/bin"
git rev-parse HEAD > "$FRONTIER_OUT/checkpoint.txt"
```

Use Python 3.10+ and a working system linker. All Python checkers and Rust
sources use their standard libraries only. Write new receipts to the temporary
output directory; do not overwrite accepted repository evidence.

## 2. Exact Rust build

```bash
rustup toolchain install 1.100.0 --profile minimal
FRONTIER_RUSTC="$(rustup which --toolchain 1.100.0 rustc)"
export FRONTIER_RUSTC
"$FRONTIER_RUSTC" -Vv > "$FRONTIER_OUT/rustc-version.txt"
for FRONTIER_NAME in frontier frozen_cuts pair_clock; do
  "$FRONTIER_RUSTC" --edition=2024 -D warnings -C opt-level=2 \
    "$FRONTIER_SRC/$FRONTIER_NAME.rs" -o "$FRONTIER_OUT/bin/$FRONTIER_NAME"
  "$FRONTIER_RUSTC" --edition=2024 -D warnings --test \
    "$FRONTIER_SRC/$FRONTIER_NAME.rs" -o "$FRONTIER_OUT/bin/$FRONTIER_NAME-tests"
  "$FRONTIER_OUT/bin/$FRONTIER_NAME-tests" > "$FRONTIER_OUT/$FRONTIER_NAME-tests.txt"
done
```

If already installed without rustup, set FRONTIER_RUSTC to the direct binary.
Do not pass `+1.100.0` to a direct rustc. Require release 1.100.0, commit
`0ef1bc386059596dada8fb65b50425aab2ea637a`, 2026-11-09, LLVM 23.1.5. Record any
target/binary-hash difference rather than substituting an older compiler.
Expected targeted unit-test counts are 2, 3 and 4 respectively.

## 3. Rust versus independent exact oracle

```bash
timeout 60 python3 "$FRONTIER_SRC/check_prototype.py" \
  --binary "$FRONTIER_OUT/bin/frontier" --max-n 8 \
  --out "$FRONTIER_OUT/prototype-checks.json"
timeout 60 python3 "$FRONTIER_SRC/check_refinements.py" \
  --frozen "$FRONTIER_OUT/bin/frozen_cuts" \
  --pair "$FRONTIER_OUT/bin/pair_clock" --max-n 8 \
  --out "$FRONTIER_OUT/refinement-checks.json"
python3 "$FRONTIER_SRC/run_operation_counts.py" \
  --frozen "$FRONTIER_OUT/bin/frozen_cuts" \
  --pair "$FRONTIER_OUT/bin/pair_clock" \
  --out "$FRONTIER_OUT/operation-counts.json"
```

The original exhaustive calls had a 60-second budget. A slower host timeout
is an incomplete replay, not a mathematical disproof. Keep the partial error
before changing a recovery-only budget. The count driver uses 12 cases and a
30-second child budget; it measures logical records/index probes, not timing,
CPU, RSS, throughput, latency percentiles, or physical isolation.

## 4. Mathematical and abstract recovery checks

```bash
timeout 60 python3 "$FRONTIER_SRC/math/verify_frontier.py" > "$FRONTIER_OUT/math-verification.json"
timeout 60 python3 "$FRONTIER_SRC/sources/independent_recourse.py" > "$FRONTIER_OUT/independent-recourse-results.json"
timeout 60 python3 "$FRONTIER_SRC/certificates/check_certificates.py" > "$FRONTIER_OUT/certificate-checks.json"
timeout 60 python3 "$FRONTIER_SRC/certificates/check_frozen_cuts.py" > "$FRONTIER_OUT/frozen-cuts-checks.json"
timeout 60 python3 "$FRONTIER_SRC/certificates/check_thresholds.py" > "$FRONTIER_OUT/threshold-checks.json"
timeout 60 python3 "$FRONTIER_SRC/math/verify_stable_ideal_classification.py" > "$FRONTIER_OUT/stable-ideal-verification.json"
timeout 60 python3 "$FRONTIER_SRC/math/verify_implicit_recovery_heads.py" > "$FRONTIER_OUT/implicit-recovery-verification.json"
timeout 60 python3 "$FRONTIER_SRC/certificates/check_sparse_recovery.py" > "$FRONTIER_OUT/sparse-recovery-checks.json"
```

The source-review threshold checker writes beside itself. Copy this standalone
file before running so the accepted receipt remains unchanged:

```bash
cp "$FRONTIER_SRC/sources/untagged_thresholds.py" "$FRONTIER_OUT/untagged_thresholds.py"
timeout 60 python3 "$FRONTIER_OUT/untagged_thresholds.py" > "$FRONTIER_OUT/untagged-thresholds-stdout.txt"
```

It creates `untagged-thresholds-results.json` in FRONTIER_OUT and imports no
other candidate source. Its copied source content must retain the original hash.

## 5. Evidence scope

Compare source hashes, exact case counts and negative controls with the named
accepted JSON receipts. Binary hashes and host layout may vary by target;
record differences rather than normalizing them away. The evidence manifest
binds retained source, proofs and compact results, excluding itself and bytecode
caches. No binaries or large exhaustive trace dumps are committed.

`prototype-checks.json` covers the first immutable DAG; `refinement-checks.json`
covers dense/run/tagged and pair Rust. `threshold-checks.json` additionally
checks complete finite generated max/min closure. Implicit-head replay assumes
a complete accepted prefix; sparse-recovery checks prove only the width-drop
lemma and negative controls. The durability checker uses an abstract record
failure model, not real filesystem crashes. Ordinary proofs and finite checks
are not a Lean kernel proof, weak-memory verification or engine speed claim.

Finish with `git diff --check` and ensure the exact parent comparison changes
only `research/dependency-frontier/`. Preserve any mismatch before revising a
claim. Never run the unfinished #19 search as part of this reproduction.
