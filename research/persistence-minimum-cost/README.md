# Independent persistence cost research

Issue: https://github.com/nazozero/nazo-state/issues/49
Branch: `research/persistence-minimum-cost-20261130`
Base: `306d40af3cbf2fa591ddc7735064078ce2000903`

The frozen baseline contains the five production Rust modules from that exact
commit. Only its package name and absent README metadata differ. It is compiled
in the same benchmark binary as the candidate; no alternate durability mode is
used. Rust 1.100.0, Edition 2024.

Inherited contracts: sync before publication, atomic transaction frames, fail-stop
after uncertain I/O, strict corruption rejection, durable file-and-directory
checkpoint replacement. See the root `docs/semantics.md` and
`docs/persistence-review.md`.

Initial candidate: combine the existing frame header and payload in vectored I/O
without a payload copy or log-format change. Partial writes, interrupted syscalls
and zero-progress writes require explicit handling. No performance claim yet.

## Current candidates

C1 is the single-frame vectored-write source `93af9d04`. The same-binary
benchmark and its build receipt are now in this directory. C2 extends submission
to at most four already queued frames (eight vectors), with no intentional wait,
new queue, frame-format change or payload concatenation. It also reads the
persistence wall/monotonic clock pair only if a TTL must be encoded. The ordinary
core, coordinator, synchronization and recovery algorithm remain the baseline.

`tests/` retains independently executed syscall faults. Its saved result identifies
the exact source it validated; it must not be silently attributed to a later
candidate. `kevy-audit/` retains the minimal cross-shard crash and failed-sync
counterexamples. `bench/` validates full payloads, exact cardinality and recovery.

`run.py` serializes experiments with `/tmp/nazo-state-round5-timing.lock`, keeps
every planned aggregate and requires a frozen ELF receipt. Pilot samples are
explicitly insufficient for P99.9. The formal plan is five workloads, five
engines, three repetitions and 100,000 successful observations per run.

Only source, reproducible scripts and essential aggregates belong in the
repository. Build directories, WALs and per-operation samples stay outside it.
