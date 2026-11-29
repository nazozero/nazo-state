# Local residual publication — Issue 25

Independent research from fixed parent
`e4743a0748e783bebbd7746edddb78c878ee7ef4`, on
`research/issue-25-local-residual-publication`.

Start with the [Chinese research report](REPORT.zh_CN.md), the
[recovery entry](RESUME.md), and the [evidence contract](CONTRACT.md).
The tracking issue is https://github.com/nazozero/nazo-state/issues/25.

## Accepted construction and scope

A tree-edge word contains data and its pending affine interpretation. Local
maximum-generation evidence removes unnecessary phase observations; the last
installed data edge is also the atomic commit witness. A fixed hidden balancing
root then permits arbitrary visible scalar replacement with exactly L shared
data stores on its root path, no separate publication store and no settlement.

These are finite, sequentially consistent, single-writer constructions with
nonwrapping generations. They are not a complete state engine, unbounded
reclamation scheme or general overlapping multiwriter transaction protocol.
The Rust anchor word is an actual AtomicU64: base16/delta16/generation16/anchor16.
Its modifying-generation budget is 65,535; exhaustion is explicit.

| Material | Purpose |
|---|---|
| [Core theory](theory/THEORY.md) | Complete state invariant, maximum-generation summary, interval proof, boundary witnesses |
| [Anchor theorem](theory/ANCHOR.md) | Commit using the final data edge; one counterpart settlement for swaps |
| [Observable boundary](theory/OBSERVABLE_BOUNDARY.md) | Public query domain, hidden-root replacement, zero settlement |
| [Batch construction](theory/BATCH.md) | Prepared multi-state changes; residual-cover/matching cost formula |
| [Dynamic interface](theory/DYNAMIC_INTERFACE.md) | Occupancy, topology, stable native identity, panic and durability obligations |
| [Adversarial review](sources/REVIEW.md) | Independent challenges, source-qualified reviews and restricted colored model |
| [Prior work](sources/PRIOR_ART.md) | Primary sources and precise limits on originality claims |
| [Failures](FAILED_APPROACHES.md) | Counterexamples, scope corrections and retained negative controls |
| [Checker guide](checker/README.md) | Independent direct-array specification, finite state budgets and controls |

## Reproduce accepted prototype evidence

Required: Python 3 standard library, rustup with exact Rust 1.100.0, and its
Clippy/rustfmt components. The crate uses Edition 2024 and no dependencies.
Run from the repository root:

```sh
python3 research/local-residual-publication/verify.py --out /tmp/issue25-verification
```

The default entry checks formatting, lint, 12 tests, all three release history
harnesses, the independent array specification, operation counts, both oracle
reference suites, the observable-domain finite model and two anchor negatives.
Each command has a 60-second timeout. The manifest records the exact source
commit, source hashes, compiler, commands, output hashes and completion status.

Add `--models` for a full replay of the larger accepted C/anchor state spaces,
algebra sweep, prepared batch model and fixed-edge-owner model. The accepted
large results were already run from their frozen checkpoints; unchanged models
need not be expanded merely because documentation changed. A timeout means no
verdict and preserves the available partial evidence.

Outputs go to a separate scratch directory. Raw histories and compiled binaries
are intentionally not checked in; compact receipts and negative witnesses are.
`results/verification-manifest.json` is the 17-command acceptance run from C6
`4b73c51bee0afc3814e1ccd09a294ef6521e39a4`. The earlier 16-command C5 manifest is
`results/checkpoint5-verification-manifest.json`; its corresponding historical
receipt contents are recoverable at C6. Never relabel an old receipt with a new
source hash.

## How to read the costs

Three associated symbols do not mean three total atomic loads: the prototype
uses two collections, hence at most six incident loads per successful point
attempt, with at most one additional anchor load during an interleaved repair.
Retries are charged separately. Quiescent visible replacement reads need no
additional anchor. Counts are not latency or throughput measurements.

No explicit algorithm CAS/fetch_add is used in these scalar protocols. SC
stores lower to xchg on the inspected x86_64 Rust 1.100.0 target; hardware
synchronization has not disappeared. Harness event-clock RMW, Arc ownership,
initialization, path work, operand reads and retained object bytes are separate
costs and must not be hidden behind the data-store formula.

## Research gates

Mathematical discoveries, parameterized constructions and experimental
prototypes are accepted at their stated restrictions. Mature algorithm and
complete engine requirements remain separate. Current open questions include
unrestricted overlap/admission, safe generation reuse, evolving topology,
borrow/retire information, panic staging and stable-log-before-publication.
The issue remains open; there is no automatic merge to main.
