# Reproduce the accepted Issue #27 evidence

This runbook reproduces the retained C0–C3 finite evidence from the **currently
checked-out Git commit**. It builds the three new Rust prototypes and the
unchanged inherited cut evaluator, then runs the bounded Python checkers.
The accepted mathematical arguments are in the linked theory and review
documents; finite agreement is supporting evidence rather than a substitute
for their proofs.

Use Bash, Git, `tar`, Python 3.10 or newer, and an already installed Rust
**1.100.0** toolchain accessible through `rustc +1.100.0`. Compilation also
requires the toolchain's ordinary native linker. Every Rust source below is
standalone and uses only the standard library; every Python checker uses only
the standard library. No Cargo dependency resolution or network access is
needed for this replay.

Run the Bash blocks in order in the **same shell**, starting anywhere inside
the checkout. Several checkers write a receipt beside their own source file.
The first block therefore exports both research subtrees into a disposable
directory. This also preserves the relative paths used to read and hash the
frozen parent files. Uncommitted working-tree changes are not included in
`git archive`; the selected commit is recorded explicitly.

## 1. Export the selected commit

```bash
set -euo pipefail

N27_SOURCE_REPO=$(git rev-parse --show-toplevel)
N27_CHECKPOINT=$(git -C "$N27_SOURCE_REPO" rev-parse HEAD)
N27_REPLAY=$(mktemp -d "${TMPDIR:-/tmp}/nazo27-replay.XXXXXXXX")
N27_TREE="$N27_REPLAY/tree"
N27_BIN="$N27_REPLAY/bin"
N27_OUT="$N27_REPLAY/out"
N27_RESULTS="$N27_OUT/generated"
export N27_CHECKPOINT N27_OUT

mkdir -p "$N27_TREE" "$N27_BIN" \
  "$N27_RESULTS/algebra" "$N27_RESULTS/graph" "$N27_RESULTS/verification"
git -C "$N27_SOURCE_REPO" archive "$N27_CHECKPOINT" \
  research/sparse-retrieval research/cross-track-audit \
  | tar -x -C "$N27_TREE"
cd "$N27_TREE"
printf '%s\n' "$N27_CHECKPOINT" > "$N27_OUT/selected-commit.txt"
```

The archived parent subtree is used as frozen input. These commands do not
run another researcher's search, fetch a live issue, or inspect another
research workspace. In particular, this is not the original H=5 search.

## 2. Check the source manifest before generating receipts

The root [MANIFEST.json](MANIFEST.json) binds the current research files and
the inherited inputs by byte count and SHA-256. Its own identity comes from
the selected Git commit. Its `evidence_checkpoint` identifies the accepted
C3 evidence commit; a later documentation commit can legitimately have a
different selected SHA. Do not require those two values to be equal.

The following block checks every manifest entry and preserves the accepted
JSON files under `out/accepted/` before any replay overwrites disposable
copies. The original checkout remains untouched.

```bash
python3 - <<'PY'
import hashlib
import json
import os
from pathlib import Path
import sys

if sys.version_info < (3, 10):
    raise SystemExit("Python 3.10 or newer is required")
if sys.flags.optimize:
    raise SystemExit("Run with Python assertions enabled; do not use -O")
base = Path("research/sparse-retrieval")
manifest = json.loads((base / "MANIFEST.json").read_text())
assert manifest["fixed_parent"] == "e4743a0748e783bebbd7746edddb78c878ee7ef4"
assert manifest["branch"] == "research/27-sparse-retrieval"
assert str(manifest["edition"]) == "2024"

def verify(path, expected):
    data = path.read_bytes()
    assert len(data) == expected["bytes"], f"byte count mismatch: {path}"
    assert hashlib.sha256(data).hexdigest() == expected["sha256"], \
        f"SHA-256 mismatch: {path}"

for relative, binding in manifest["files"].items():
    verify(base / relative, binding)
for relative, binding in manifest["inherited_files"].items():
    verify(Path(relative), binding)

out = Path(os.environ["N27_OUT"])
for relative in manifest["files"]:
    if relative.endswith(".json"):
        destination = out / "accepted" / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes((base / relative).read_bytes())

record = {
    "status": "passed",
    "selected_commit": os.environ["N27_CHECKPOINT"],
    "evidence_checkpoint": manifest["evidence_checkpoint"],
    "research_files": len(manifest["files"]),
    "inherited_files": len(manifest["inherited_files"]),
    "python": sys.version,
}
(out / "source-precheck.json").write_text(json.dumps(record, indent=2) + "\n")
print(json.dumps(record))
PY
```

## 3. Compile all four standalone Rust programs

Every build uses Edition 2024 and treats warnings as errors. Optimization
keeps the fixed finite runs practical; these commands do not measure speed.

```bash
rustc +1.100.0 --version --verbose > "$N27_OUT/compiler.txt"
python3 - <<'PY'
import os
from pathlib import Path
text = (Path(os.environ["N27_OUT"]) / "compiler.txt").read_text()
assert "release: 1.100.0" in text.splitlines(), text
print(text, end="")
PY

rustc +1.100.0 --edition=2024 -D warnings -C opt-level=2 \
  research/cross-track-audit/complexity/graphic_decoder.rs \
  -o "$N27_BIN/graphic-decoder"
rustc +1.100.0 --edition=2024 -D warnings -C opt-level=2 \
  research/sparse-retrieval/algebra/gain_family.rs \
  -o "$N27_BIN/gain-family"
rustc +1.100.0 --edition=2024 -D warnings -C opt-level=2 \
  research/sparse-retrieval/algebra/four_unavailable.rs \
  -o "$N27_BIN/four-unavailable"
rustc +1.100.0 --edition=2024 -D warnings -C opt-level=2 \
  research/sparse-retrieval/graph/whitney_switch.rs \
  -o "$N27_BIN/whitney-switch"
```

The accepted compiler identified itself as
`rustc 1.100.0 (0ef1bc386 2026-11-09)`. The replay records its full compiler
identity in `out/compiler.txt`.

## 4. Replay the inherited-tool acceptance and binary graph evidence

The first command compares the frozen evaluator with a fresh coefficient
enumerator and exact finite adaptive decision-tree optimizer. It is the
660-case independent acceptance gate, not a rerun of the parent's entire
historical verification batch.

The graph commands compare their own full coefficient enumeration with the
inherited evaluator. Their receipts also retain full representative
encodings, target and forbidden indices, contracted components, hint and raw
support, and computed cost. The Whitney Rust executable runs sequential
update/recoding histories separately from those independent checks.

```bash
python3 research/sparse-retrieval/verification/acceptance.py \
  --rust "$N27_BIN/graphic-decoder" \
  --out "$N27_RESULTS/verification/baseline-receipt.json"

python3 research/sparse-retrieval/graph/verify_component_costs.py \
  --binary "$N27_BIN/graphic-decoder" \
  --output "$N27_RESULTS/graph/component-costs.json"
python3 research/sparse-retrieval/graph/verify_whitney_switch.py \
  --binary "$N27_BIN/graphic-decoder" \
  --output "$N27_RESULTS/graph/whitney-switch.json"
python3 research/sparse-retrieval/graph/verify_bipartite.py \
  --binary "$N27_BIN/graphic-decoder" \
  --output "$N27_RESULTS/graph/bipartite-comparator.json"

"$N27_BIN/whitney-switch" > "$N27_RESULTS/graph/whitney-switch-rust.json"
```

| Receipt | Fixed scope | Expected accepted evidence |
| --- | --- | --- |
| `verification/baseline-receipt.json` | H=1,2 with L=1..3; H=3 with L=1..2; unit and weighted costs | 660 cases: 524 feasible and 136 infeasible; all 660 compared with Rust; zero-target, unavailable-parallel, allowed-parallel, restricted-promise, weighted and corrupted-support controls |
| `graph/component-costs.json` | Cycles C3..C8, every target and every forbidden subset with f=0..n−2; Petersen graph, every target and f=0,1; full hints and each possible omitted vertex | 17,075 query instances; 145,703 coefficient checks; K4 and W5 sparse-basis controls examine 168 and 20,160 invertible transforms, with 24 and 120 accepted sparse bases; K4 is also a negative girth control |
| `graph/whitney-switch.json` | (p,r)=(1,1),(2,1); both orientations; every target and f=0,1 | 1,040 query instances; 32 raw-basis recoding identities; 552 update/recoding commutations; worst f=0 data-cell costs 4→3 and 6→4 |
| `graph/bipartite-comparator.json` | K(t,t−1), t=3,4,5; every target and f=0,1,2 | 4,720 query instances; 86,624 coefficient checks; worst-cost profiles (t−1,t,2t−2) |
| `graph/whitney-switch-rust.json` | p=1..8, r=1..4, hence 32 parameter families | 5,920 overwrites; 4,736 switches; 383,488 endpoint queries; 54,336 internal z reads plus 9,472 terminal read-modify-write reads, totaling 63,808 hint reads |

For a Whitney switch, the two terminal hint writes and the orientation-field
read/write are additional charged operations. The concrete orientation field
occupies one byte. Query profiles in the graph table count hint/raw data-cell
reads; public orientation inspection and routing have separate accounting in
[WHITNEY_SWITCH.md](graph/WHITNEY_SWITCH.md). The orientation schedule is
independent of raw values. The Rust history is same-source invariant evidence;
the Python recoding and query checks are separate independent evidence.

## 5. Replay the uniform gain construction and shared-support checks

The algebra checker's arguments are **positional**: binary first, output
receipt second. The independent uniform checker instead accepts `--rust` and
writes `verification/uniform-receipt.json` beside its own source. The batch,
scalar-union and availability scripts also have fixed receipt paths. All of
those paths are inside the disposable archive created above.

```bash
python3 research/sparse-retrieval/algebra/verify_gain_family.py \
  "$N27_BIN/gain-family" "$N27_RESULTS/algebra/receipt.json"
python3 research/sparse-retrieval/verification/uniform_acceptance.py \
  --rust "$N27_BIN/gain-family"
python3 research/sparse-retrieval/verification/batch_acceptance.py
python3 research/sparse-retrieval/verification/scalar_union_gap.py
python3 research/sparse-retrieval/verification/availability_distribution.py
```

| Receipt | Fixed scope | Expected accepted evidence |
| --- | --- | --- |
| `algebra/receipt.json` | H=3..8, L=H(H−1), GF(256) with polynomial 0x11b and gains {2,8}; every target and f=0,1,2 | 140,300 query certificates; 47,913 rank subsets of sizes 1..3; 12,288 Rust dynamic steps; exact available-cell-subset optimization for all 96 H=3 queries |
| `verification/uniform-receipt.json` | H=3,4,5 in F5, GF8 (polynomial 0b1011), GF256 (0x11b); gains {2,3}, {2,3}, {2,8}, respectively | 5,067 independent rank checks; 672 direct query certificates, each checked on three payload assignments; 384 independent Python update steps; 96 H=3 Rust certificate comparisons |
| `verification/batch-receipt.json` | H=1..3, L=2,3, two requested outputs, unit/weighted costs; cycles n=3..6, requested consecutive path length k=1..min(3,n−1) | 1,252 small cases: 804 feasible, 448 infeasible; 11 full-hint cycle cases; 51 omitted-hint cycle cases; 729 weighted K4 three-terminal assignments; 64 unit-cost parallel-raw graph constructions |
| `verification/scalar-union-gap.json` | Ordered search H=2,3 and L=2..4, stops at the first strict gap; H=3,L=4 has a fixed maximum of 5,880 generated cases | 3,509 cases generated before stopping, 2,154 feasible cases checked; union of individually optimal scalar supports costs 4 while the exact adaptive batch optimum is 3 |
| `verification/availability-distribution.json` | H=3..8, fixed target [0,1,0], every pair of distinct unavailable non-target raws | 2,947 forbidden-pair configurations; exact support-topology counts and rational mean local costs; no Rust batch repeated |

The uniform acceptance check exhausts all f≤2 forbidden sets for H=3; for
H=4,5 it uses four declared forbidden configurations per target. Its independent
update histories have 64 steps at each of H=3 and H=5, in each of the three
fields. It also retains the H=4 dense-support exception: enumeration of all
normalized solutions gives 5+8+256=269 solutions across the three fields and
shows a global cost of 11 versus the local cost of 12. Small-alphabet and Hall
footprint controls are included in the same receipt.

The uniform main checker verifies its integer inequality for H=3..128,
excluding H=4. Arbitrary-H optimality is supplied by
[UNIFORM_THEORY.md](algebra/UNIFORM_THEORY.md); the finite batch does not
exhaust every available support at H=4..8. The availability receipt's H=4
mean is a local-decoder mean, not a global-optimum claim. Its uniform
enumeration is not a workload or latency model.

The scalar-union search includes zero columns and all declared forbidden sets
on the other L−2 coordinates, with distinct nonzero target columns of weight
at most two. Its first witness establishes the strict gap. The search order
does not establish minimality over all possible encoding models.

## 6. Replay the four-unavailable frontier

These commands use the final product exponent
`a_uv = alpha^(u*v)`, with the general requirement `ord(alpha) > 3H^2`.
The finite field is F257 with alpha=3 of order 256, and the declared field
rank/query batch remains H=3..6. The earlier `v*(u+v)` exponent is a correct
superseded construction; its evidence is not added to the final model's
counts.

```bash
python3 research/sparse-retrieval/algebra/verify_four_unavailable.py \
  "$N27_BIN/four-unavailable" "$N27_RESULTS/algebra/four-receipt.json"
python3 research/sparse-retrieval/graph/verify_four_erasure_exponents.py \
  --output "$N27_RESULTS/graph/four-erasure-review.json"
```

| H | L=H(H−1)/2 | All targets, f≤3 query certificates | Column-subset rank checks, sizes 1..4 | Exact available-cell-subset optimizations | Rust dynamic steps |
| --- | --- | --- | --- | --- | --- |
| 3 | 3 | 12 | 7 | 12 | 1,024 |
| 4 | 6 | 156 | 56 | 156 | 1,024 |
| 5 | 10 | 1,300 | 385 | 0 | 1,024 |
| 6 | 15 | 7,050 | 1,940 | 0 | 1,024 |
| Total | — | 8,518 | 2,388 | 168 | 4,096 |

The separate graph checker performs its own modular Gaussian elimination on
the same 2,388 column subsets, without importing the gain-graph prototype or
the cut evaluator. It also checks 34 direct/two-edge path-gain configurations,
4,960 triangle identities and 107,880 four-cycle identities on labels 1..32,
and 32,893 integer cost-bound cases across H=3..256 and k=1..H. Its 12
undirected Hamilton cycles on labels 1..5 have signed exponents

`35, -1, 8, 12, 5, -23, 20, -17, 12, 12, 12, -9`.

The independent receipt includes rational equality-system ranks at H=4,5
and three negative controls. The main algebra receipt separately checks the
equality-system ranks modulo 257 for H=4..12 and the integer bound for
H=6..128, k=5..H. These larger numerical ranges concern scalar inequalities
or support equations, not additional F257 encoder/query batches. The
all-H exact read theorem and its field-order hypotheses are in
[FOUR_UNAVAILABLE.md](algebra/FOUR_UNAVAILABLE.md) and
[FOUR_ERASURE_REVIEW.md](graph/FOUR_ERASURE_REVIEW.md).

## 7. Collect fixed-path receipts and compare retained results

All twelve generated receipts are collected under `out/generated/` with
their original relative names. The following comparison ignores JSON object
key order and formatting, but requires equality of the deterministic values,
counts, witnesses, source hashes and canonical stream hashes. A difference
requires inspection; do not overwrite accepted evidence to make it match.

```bash
python3 - <<'PY'
import json
import os
from pathlib import Path
import shutil

base = Path("research/sparse-retrieval")
out = Path(os.environ["N27_OUT"])
generated = out / "generated"
for name in ["uniform-receipt.json", "batch-receipt.json",
             "scalar-union-gap.json", "availability-distribution.json"]:
    shutil.copyfile(base / "verification" / name,
                    generated / "verification" / name)

receipts = sorted(generated.rglob("*.json"))
assert len(receipts) == 12, f"expected 12 generated receipts, got {len(receipts)}"
for path in receipts:
    relative = path.relative_to(generated)
    expected = json.loads((out / "accepted" / relative).read_text())
    actual = json.loads(path.read_text())
    assert actual == expected, f"receipt differs: {relative}"
print(json.dumps({"status": "passed", "matching_receipts": len(receipts),
                  "output_directory": str(out)}))
PY
```

The replay directory, binaries, compiler record and generated receipts remain
at the path printed by this final step. The accepted checkout has received no
writes. Check the source manifest only before replay: four receipt files in
the disposable tree are intentionally regenerated during the run.

## Evidence accounting and stopping boundaries

The tables report each retained receipt's declared coverage. They are not a
single sum of distinct experiments. In particular:

- Comparing a graph query with Rust and with coefficient enumeration is two
  methods on one instance; its query count is reported once.
- The independent four-erasure checker repeats the same 2,388 finite rank
  configurations as the algebra checker. It adds an independent method, not
  2,388 new configurations.
- The uniform independent check overlaps H=3 query certificates and some
  GF256 rank subsets already present in the main batch. Its other fields and
  independently implemented update histories are identified separately.
- Exact support-subset optima are verified for the 96 uniform H=3 queries
  and the 168 four-unavailable H=3,4 queries. Remaining finite certificates
  establish reconstruction and measured support; their global optimality
  follows from the stated proofs with their explicit hypotheses.
- Rust dynamic histories are same-source executable invariant checks.
  Independent Python histories and coefficient identities are separately
  labeled. Neither kind tests concurrent publication, persistence, TTL,
  arbitrary-key lookup, or ownership of arbitrary Rust native payloads.

All loops above have fixed finite ranges. The uniform algebra checker also
enforces a 120-second elapsed batch budget after each H; the four-unavailable
algebra checker enforces 60 seconds after each H. These are stopping guards,
not interrupting timeouts or benchmark measurements. Other checkers stop
at their fixed ranges (the scalar-gap checker stops earlier upon its retained
witness). If a guard fails on a slower machine, preserve that result and
distinguish it from a mathematical assertion failure; increasing a guard is
a changed verification configuration and must be recorded separately.

This replay does not start an unbounded search, repeat the protected H=5
research, or claim worldwide novelty. The source-level prior-art boundaries,
model assumptions, counterexamples and mathematical proofs remain part of
the accepted result and should be reviewed alongside the receipts.
