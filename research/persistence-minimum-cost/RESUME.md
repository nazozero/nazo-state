# Persistence research recovery checkpoint

Issue #49; draft PR #55; branch `research/persistence-minimum-cost-20261130`.
Fixed baseline 306d40af3cbf2fa591ddc7735064078ce2000903. Production candidate
7fc097ac3e8d1cdd83ab0abc679d5c4ea1b8b14c (same production as a7d808c):
four already-queued frames per writev plus lazy persistence clocks.

Correctness: root debug/release/no-default and strict Clippy pass. Independent
22 syscall fault cases pass, including cross-frame/chunk EIO. F public F8
b5ef6e8db9dd6e26e99fada09f953e92ec076ec0 accepts the two-file patch cleanly;
57 ordinary + 2 doc tests pass. Preserve F changes by applying hunks, not replacing
its durable.rs. See evidence/f-handoff-check.json and f-handoff.patch.

Local pilots (12 C1 + 12 C2) are fully retained in evidence CSVs. They are short,
mixed in result, below P99.9 admission and NOT a universal promotion.
C1 ELF and C2 ELF build receipts identify their exact source.

Independent CI full-matrix first attempt 46286095816 stopped after 2 successful
tx2 rows, on Valkey startup/recovery LOADING. INFO PID was not a readiness gate;
benchmark now awaits PONG after identity verification. No measured retries were
added. Retained first-attempt artifact 15320034168 and compact evidence are not
mixed into the replacement formal campaign. Production code is unchanged.

Next: publish readiness fix and trigger the same 75-run matrix on an independent
CI host, plus 8 separate snapshot/recovery runs, syscall counts and optional
software on-CPU sampling. Validate full matrices/HDR/source receipts using
analyze.py; retain minimal per-run data and both positive and adverse results.

Comparable scope is successful sync + selected atomic-write recovery, not all
error/schema/corruption/file-lifecycle guarantees. See COMPARABILITY.md.
No physical power-loss experiment or general cross-engine victory is claimed.

Local root /workspace/scratch/26968289c7f1. Full first artifact at ci-first-attempt/;
local pilots at pilot-writev/ and pilot-batch4/. Compilation/timing on this shared
local host must hold /tmp/nazo-state-round5-timing.lock. Formal CI uses its own
runner and never mixes numbers with this host.
