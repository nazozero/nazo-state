# Recovery entry

Issue: #32. Branch: `research/round4-hardware-support-issue32`.
Base: `306d40af3cbf2fa591ddc7735064078ce2000903`.

## Fixed checkpoints

- C0 `a99b4642e381110dad9a3373a2648340814ef81b`: predecessor source inventory and experiment contract.
- C1 `a599a63b8284f3f243430e9f719d9fae6f72dfaf`: first complete executable kernels and proofs.
- C2: this source revision. See Issue #32 for its immutable commit link. Adds canonical fused seal selection and continuous marked repair, and retains C1 evidence.

Pinned inputs: `SOURCE_SNAPSHOT.json`. Experiment contract: `EXPERIMENTS.md`.
The standalone Rust 1.100.0 / Edition 2024 harness compiles without external crates.
Current hardware admission is blocked: no physical topology/exclusivity evidence;
cycles PMU probe returns ENOENT. Affinity is only a logical-CPU observation.

Active work is confined to this directory. Do not modify other researchers'
branches. Never treat a previous source-only checkpoint as a performance result.

## Completed evidence

C1: 519 rows (405 throughput, 56 latency, 58 census), retained in
`results/c1-exploratory.csv`. Source/binary remained unchanged during the matrix.
Every unavailable PMU count remains null. The source binding and environment are
in the adjacent provenance JSON. Local work directories and binaries are ignored.

The audit found and corrected biased hash-bit latency sampling and a stale-binary
source-binding shortcut before accepted measurements. C1 exposed expensive
generic seal selection and a fixed marked update that stops repairing. C2
addresses these with a proved canonical specialization and a forced-repair trace,
without weakening the candidate's stated operation contract.

## Reproduction

From repository root, with Rust 1.100.0 installed:

```sh
cargo +1.100.0 test --manifest-path research/hardware-round4/harness/Cargo.toml --offline
python3 research/hardware-round4/tools/run.py --profile explore --repetitions 3 --cpus 0,1,2,3,4,5,6,7 --tails --census --output research/hardware-round4/work/full-explore
python3 research/hardware-round4/tools/retain.py research/hardware-round4/work/full-explore --name reproduced-exploratory
```

Use the exact C1 checkout to reproduce the C1 case matrix. C2 adds new cases.
CPU numbers must be replaced with an actually available, recorded logical mask.
This command produces exploratory evidence only. Formal mode deliberately
refuses to self-certify physical reservation; follow `EXPERIMENTS.md` for the
separate host-admission evidence before any formal claim.

Next: freeze C2; run the targeted five-repetition seal/marked matrix; retain its
source-bound evidence; consolidate findings and follow-up mathematics. The finite
implicit controller is currently a proved/checked compilation construction, not
a timed Rust implementation. Full variable-key concurrent lifetimes, expiry and
renewal, compositional transactions and durability remain separate engine gates.
