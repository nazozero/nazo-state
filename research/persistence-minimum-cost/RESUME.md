# Persistence research recovery checkpoint

Issue #49; branch `research/persistence-minimum-cost-20261130`.

Fixed baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
C1: `93af9d04ef24ed2d861cefd7aeef18f4f89dc821`, single-frame writev.
See `evidence/writev-only-build.json` for its exact same-binary comparison source
manifest and compiler. C1 passed existing all-feature tests and 18 fault probes.

Current source adds four-frame submission and lazy persistence clocks. Its
correctness and full-path performance must be verified before promotion. Main is
unchanged. No speedup or cross-engine victory is currently claimed.

Read `COST_MODEL.md`, `COMPARABILITY.md`, `tests/AUDIT.md`, then the benchmark README.
Kevy 7.0.0 cross-shard crash atomicity and failure visibility are not equivalent;
use one shard for the common two-key atomic-write experiment. Redis/Valkey AOF
always can group syncs and delay both read and write replies until synchronization.

Local work root: `/workspace/scratch/26968289c7f1`. Formal runs must acquire the
shared project timing lock. C1 pilot is queued under `pilot-writev/`; frozen binary
is `/tmp/nazo-d49-writev-only`. It is reproducible from the receipt and sources.
Never interpret a test that only kills a process as a physical power-loss test.

Next: finish pilot, freeze/test minimal candidate, run exact full-path matrix,
measure syscall counts separately, report accepted and rejected changes, publish
minimal aggregates and F handoff. Do not rerun old campaigns to select fast runs.
