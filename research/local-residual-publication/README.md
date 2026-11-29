# Local residual publication — Issue 25

Independent research from fixed parent
`e4743a0748e783bebbd7746edddb78c878ee7ef4`, on
`research/issue-25-local-residual-publication`.

Start with the [Chinese research report](REPORT.zh_CN.md), the
[recovery entry](RESUME.md), and the [evidence contract](CONTRACT.md).
Tracking issue: https://github.com/nazozero/nazo-state/issues/25.

## Accepted scalar prototype and extended theory

Observable residual coverage makes commit phase locally inferable. For a fixed
linear decoder, every changed observable row must see the final committing cell
under the stated local-seal grammar. A hidden balancing root makes a single
visible replacement satisfy that condition. The final data-edge installation
commits; each visible point decodes its own incident words and validates them.
There is no remote phase read, anchor address, shared publication counter,
settlement, route preflight or dynamic path allocation in this restricted type.

The actual AtomicU64 layout is base16/delta16/generation31/seal1. A nonzero
root-path replacement uses exactly L shared stores including commit; N visible
positions use N packed edge words. The finite modifying-generation budget is
2^31-1 and exhaustion stops before mutation. Public indices exclude the root.
The type does not admit generic swaps, cleanup or abort.

These are sequentially consistent single-writer constructions. Separate
fixed-owner plane and sparse-slot theorems extend the mathematics to independent
writers; their limited coherent-state control is not a Rust multiwriter engine.
No unrestricted reclamation, dynamic key directory or general overlapping
transaction claim follows from the scalar prototype.

The same observable-coverage condition now has a parameterized fixed-group
construction: one paid redundant group cell introduces a kernel parameter that
changes repair support without changing the logical update. A nonzero mode
minimizes the exact support within its stated one-cell family. Pair and group
proofs have independent finite coherent-state evidence; the Rust tree type has
not been extended to those interfaces.

| Material | Purpose |
|---|---|
| [Local seal theorem](theory/LOCAL_SEAL.md) | Pure local phase inference; general observable coverage criterion; complete reader proof |
| [Independent seal review](sources/SEAL_REVIEW.md) | Separate derivation, exact negative controls, source-qualified implementation review |
| [Core theory](theory/THEORY.md) | Earlier maximum-generation summary, interval proof and boundary witnesses |
| [Anchor theorem](theory/ANCHOR.md) | Final data edge as commit; one counterpart settlement for swaps |
| [Observable boundary](theory/OBSERVABLE_BOUNDARY.md) | Hidden-root replacement with an address-bearing anchor and zero settlement |
| [Batch construction](theory/BATCH.md) | Prepared multi-state updates; residual-cover/matching cost formula |
| [Fixed pair chords](theory/PAIRED_CHORDS.md) | Fundamental-cycle shift, paired commit coverage and restricted exact support optimum |
| [Fixed group cell](theory/FIXED_GROUP_CELL.md) | Arbitrary prepared fixed-group changes; mode-selected kernel parameter |
| [Group review](sources/GROUP_REVIEW.md) | Independent derivation, one-store uniform-delta boundary and full preparation costs |
| [Writer planes](theory/COLORED_PLANES.md) | Fixed owner domains, overlapping tree paths, owner selection and restricted vector reads |
| [Plane review](sources/PLANE_REVIEW.md) | Sparse O(N(1+log K)) slot proof and complete addressing costs |
| [Lifetime information](theory/LIFETIME_INFORMATION.md) | Silent-borrow indistinguishability; bounded lease algebra and explicit obligations |
| [Dynamic append](theory/DYNAMIC_APPEND.md) | Obsolete-footprint counterexample and charged finite layout models |
| [Dynamic interface](theory/DYNAMIC_INTERFACE.md) | Occupancy, stable native identity, panic and durability obligations |
| [Prior work](sources/PRIOR_ART.md) | Primary sources and precise limits on originality claims |
| [Failures](FAILED_APPROACHES.md) | Counterexamples, scope corrections and negative controls |
| [Checker guide](checker/README.md) | Independent direct-array specification and finite budgets |

## Reproduce evidence

Required: Python 3 standard library, rustup with exact Rust 1.100.0, and its
Clippy/rustfmt components. The crate uses Edition 2024 and no dependencies.
Run from the repository root:

```sh
python3 research/local-residual-publication/verify.py --out /tmp/issue25-seal-verification --focus-seal
```

This is the accepted focused gate: formatting, lint, all 18 Rust tests, build,
new actual seal histories and independent verdict, operation counts, local-seal
finite model, bounded lease arithmetic and coherent plane algebra. Ten commands
passed from clean C8 source `a9a3f969c2b460b81127ea04f86b3196514ccb48`.
Each command has a 60-second cap; the plane script additionally has its own
10-second /20,000-image budget. Timeouts preserve partial evidence and mean no
verdict, not a mathematical failure.

Omit `--focus-seal` to run all four history harnesses and the earlier focused
controls. Add `--models` for the larger C/anchor state spaces, algebra sweep,
prepared batch model and fixed-edge-owner model. The original 17-command C6 and
16-command C5 receipts remain separate; new source hashes never overwrite old
acceptance. Unchanged large models need not be rerun merely for documentation.

| Receipt | Source checkpoint | Meaning |
|---|---|---|
| `results/verification-manifest.json` | C8 `a9a3f969c2b460b81127ea04f86b3196514ccb48` | Ten focused seal acceptance commands |
| `results/checkpoint6-verification-manifest.json` | C6 `4b73c51bee0afc3814e1ccd09a294ef6521e39a4` | Seventeen observable replacement/oracle commands |
| `results/checkpoint5-verification-manifest.json` | C5 `b77046b589a97f2d6d25d206fdb6044bfe5232a7` | Sixteen earlier anchor/batch/colored acceptance commands |
| `results/group-verification-manifest.json` | C10 `2d6879b4761c690710e86ee385fc2321a452296d` | Two fixed pair/group finite algebra checks; no Rust changes |

The manifests bind source hashes, compiler, commands, output hashes and
completion. Old receipt contents remain recoverable at their commits. The
current per-variant history receipts total 1,504 histories, including 96 actual
threaded histories; duplicate C5/C6 runs are not added to inflate that count.

Replay the small C10 extensions separately without rerunning Rust:

```sh
python3 research/local-residual-publication/checker/paired_chords.py --out /tmp/issue25-paired-chords.json
python3 research/local-residual-publication/checker/group_cell.py --out /tmp/issue25-group-cell.json
```

Each script has a 10-second /20,000-image internal budget. The pair receipt has
1,062 mixed request prefixes and 7,653 visible checks. The group receipt covers
1,088 two-bit delta vectors, 3,264 nonzero epsilon candidates and 47,950 visible
checks, including one short mixed sequence. These are coherent algebra, not
reader-load SC or Rust group transaction acceptance. A one-store nontrivial
group request requires one identical nonzero delta at every member.

### Exact history input archives

The accepted C5, C6 and C8 history inputs are retained as gzip JSONL files under
`results/history-inputs/`, totaling 57,518 compressed bytes. This preserves
actual nondeterministic thread observations as well as generated schedules.
`results/history-archive.json` records original and compressed SHA-256, exact
source checkpoint, oracle hash and counts. Binaries remain reproducible outputs
outside the repository; archives are input evidence, not benchmark data.

For example, extract and recheck the exact accepted seal input:

```sh
python3 - <<'PY'
import gzip
from pathlib import Path
source = Path('research/local-residual-publication/results/history-inputs/c8-seal.jsonl.gz')
Path('/tmp/issue25-seal-history.jsonl').write_bytes(gzip.decompress(source.read_bytes()))
PY
python3 research/local-residual-publication/checker/verify_histories.py /tmp/issue25-seal-history.jsonl --summary-only
```

For historical C5 oracle identity, use its pinned source; the current extended
oracle also accepts replacement operations but is a distinct recorded version.

## How to read the costs

Three associated symbols do not mean three total atomic loads. The uniform
reader uses two collections, hence at most six incident loads per successful
point attempt. The local-seal type has no additional phase/anchor load even
during a repair. Retries remain charged. A degree-one one-load specialization
is mathematically available but not implemented in this uniform baseline.

No explicit algorithm CAS/fetch_add is used in these scalar protocols. SC
stores lower to xchg on the inspected x86_64 Rust 1.100.0 target; hardware
synchronization has not disappeared. Harness event-clock RMW, Arc ownership,
initialization, route work, operand reads, sparse lookup metadata and retained
object bytes are separate costs. Operation counts are not timing results.

## Research gates and next action

Mathematical discoveries, parameterized constructions and experimental
prototypes are accepted at their stated restrictions. Mature algorithm and
complete engine requirements remain separate. The next exact research actions
are in `RESUME.md`: a minimal Rust fixed-group interface with exact addressing
and preparation costs, sparse owner slots, finite generation reuse, native
acquisition and retirement, and coherent dynamic layout observation. FnOnce, exact TTL, panic
staging and stable-log-before-publication remain final engine requirements.
The issue remains open; no automatic merge to main has been made.
