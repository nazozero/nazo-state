# Shard owner alignment: ordinary paired gate

This source-only helper derives from the reviewed Usage ordinary gate at
`ab004b84a1863d3850378f45705ccd1865cb6ef6`. It selects nine exact ordinary tests
on each of two source arms and two core configurations: 36 planned executions,
comprising eight layout tests and 28 existing normal core/snapshot tests.
No local compilation, product execution, publication, or performance claim is
made by preparation.

Both roles start at immutable `493ae079bae68d83fcee81c67a25ab261b977554` and
apply the frozen common layout fixture. Only the candidate adds the three-path
alignment patch: move Table alignment to ByteStore's Shard owner and preserve
snapshot::MemoryShard's original 64-byte alignment explicitly. The fixture
holds the historical Table alignment at 64 in an independent reference wrapper;
the original size assertions remain intact. Complete staged trees and all 2732
source-manifest entries must match frozen pins before and after each gate. This
candidate is independent of usage-components, Native singleton, service bridge,
metadata-shell and old publication-ledger changes. Baseline CI is unchanged.

The original compiler and resource contract remains fixed: Rust 1.100.0,
locked dependencies, no incremental cache, one build job, O0, no debuginfo,
enabled debug and overflow checks, and a fresh absent target per arm. Full core
has the same 11 features as the Usage gate; reduced core removes Search and
key-watch and retains the other nine. Both include sharded-bytes. Each config
is one bounded owned process group, with common then candidate builds. No
shared target or first-party artifact reuse is accepted.

Each fresh ELF is retained before testing. First, both arms execute exactly:

- `byte_memory::table::memory_tests::shard_owners_keep_cacheline_separation_and_exact_base_usage`
- `byte_memory::table::memory_tests::publication_accounting_records_and_bounds_owner_layout`

The pair reads both SHARD_LAYOUT and ACCOUNTING_LAYOUT from actual stdout,
requires fixed Shard and MemoryShard alignment, compares the declared eight
absolute size/owned-byte fields for growth, and requires both historical
reference sizes to remain equal. Field offsets are reported, not minimized.
Source-predicted sizes are not used as acceptance values. Only a completed
comparison permits the seven existing ordinary tests in each arm, covering
normal physical accounting, Access movement, deferred normal reclamation,
snapshot cuts, row ownership, and normal concurrent snapshot edits.

The reviewed owned.py and Cargo JSON parser remain byte-identical. The exact
target-crate prefilter before shell tokenization is retained. The runner logs
all actual commands, versions, source manifests, fresh Cargo producers,
features/profile, exact test stdout, and ELF identities. Its outer finally
cleans only a proved fresh owned target after group quiescence. The workflow
uploads only the supervisor-prepared safe handoff: full evidence after proved
quiescence, otherwise solely supervisor-owned execution.json, without reading
or enumerating active child outputs.

The independent verifier imports no runner. It rereads raw compiler/version
and test logs, checks source identities and equivalent producer contracts,
streams all four real ELF bodies, and checks layout comparison timing before
the remaining ordinary tests. It derives the 36 total and 8/28 split from
actual exact test lines and summaries. Missing output, nonzero exits, growth,
timeouts, and incomplete owners are preserved failures, never counted as
success.

These are selected ordinary correctness gates only. No new exception/fault
reproduction or mutation controls are included; all existing baseline tests
and complete CI stay intact. This helper cannot establish complete persistence,
unwind, feature, or service correctness, nor exclude lock/data cache-line
contention costs. Normal O3 artifacts and matched multi-reader/multi-writer,
TTL, resident-key and full TCP/embedded performance remain separate work.
