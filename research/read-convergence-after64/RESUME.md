# Closed research handoff: issue #42 after #64

Date: 2026-12-01 Asia/Shanghai.

## Decision

Keep PR #63 production commit `af3f425c13d345e168eddb91dec60ee53baee237`.
Default RandomState and 256 shards, core architecture, native storage,
transactions, TTL and writes are unchanged. No production optimization passed
the user's minimal, reproducible, general-benefit condition. End this round of
default-read optimization; do not restart architecture/hash/threshold searches.

The #64 64-shard 0.752 throughput / 1.330 CPU ratio remains a valid adverse
result. Nazo absolute throughput is almost flat across shard counts; official
Kevy's conditional low-bit bucket starts and probes vary nonmonotonically.
Ordinary Nazo reads hash once and find once. Full Eq remains necessary. This
does not prove mathematical optimality or assign all 33% to necessary security.

## Completed evidence

- Both full public #64 archives SHA-verified; 60 focused original read rows
  and earlier prepared accounting independently rechecked. All inherited
  qualification limits and unrelated adverse results remain valid.
- All 107 original candidate inputs and 43 active registry dependencies
  verified. New research is separately inventoried; the full-tree manifest
  includes the committed research inputs and evidence archives.
- Non-timed count, forced-collision and official Kevy placement diagnostics
  passed; existing prepared regression selection passed 3/3.
- New ordinary read panel: 60/60 original planned processes, kept separate
  from CNB. No new ordinary tail-latency measurement.
- New prepared panel: 100 usable results in 20 scenarios, five independent
  PIDs each, with 1600/1600 total phases meeting the 50 ms CPU/wall floor.
  Original session 8610 disappeared after 95 complete observations; original
  attempt 96 may have started but is unobservable. Five tail IDs were collected
  by the separately hashed continuation; no observed run was repeated. The
  interruption and sensitivity comparison remain explicit.
- Full lifecycle includes allocation/build/read/drop. The one adverse cell
  is 65536 keys, 64 B key, 256 shards, one reuse, Vec query: CPU1.089551,
  wall1.075646, favorable2/5; reuse2 is favorable5/5. Positive cells are a
  synthetic stable-identity, batched preparation model, not captured traffic
  or evidence for per-request temporary preparation.
- Handles are24/32 B (Vec/slice), or1.5/2 MiB for65536 identities. Additional
  stable query ownership, allocator retention and application handle lookup
  costs remain explicit. No prepared multi-thread or percentile claims.
- Counts strict Clippy passes. Prepared strict Clippy has one retained
  untimed memory-parser `collapsible_if` style failure; measured source was
  kept immutable. Do not say every lint gate passed.

## S integration

Waited for and independently checked S1's192 fixed-work processes, fault and
correctness receipts, plus S2's36 screen/8 diagnostic processes and its final
rejection JSON. Both candidates fail general performance adoption. S2 triggers
three predeclared gates: 4-thread4KiB throughput0.895178, CPU1.616073,
sync/op0.559283. Its own decision rejects without threshold iteration or a
large matrix. Retain the original persistence implementation.

S's qualified-tail-steady-v2 plan completed24/24 at04:33:43 Asia/Shanghai;
independent audit completed04:34:57. All96 active role populations meet100k,
276 paired metrics and113315 memory samples reconcile. Every cell has only
one repetition; four-caller CPU worsens in all six cells. Its written F_HANDOFF
still rejects S1/S2. S has now published frozen commit
83c20d4ec35ec9aa86bb55a57e8fddd558936b3b / Draft PR#65, with sole parent af3.
Its three production hashes and1025-member evidence archive were independently
aligned with measured inputs. The user-requested wait and integration are
complete: accept evidence and rejection decisions, not the production patch.
No benchmark, analysis or S publication wait remains.
Exact S1/S2 source, ELF and completed evidence identities were copied into the
retained independent review snapshots. Older PR#60 remains rejected. Do not
start any more read benchmarks or new optimization candidates while waiting.

## Reproduction

Read REPORT.zh_CN.md, VALIDATION.md and REPRODUCE.md. ARTIFACTS.json inventories
all archive members; SHA256SUMS checks the compact archives. Actual measured
unstripped local ELFs are retained. Extracted raw directories are ignored only
because the committed archives preserve their exact bytes.

This environment used Rust1.100.0 with:

- RUSTUP_HOME=/workspace/scratch/461b3ecd9c22/toolchain/rustup
- CARGO_HOME=/workspace/scratch/f24e11454917/toolchain/cargo
- READ_BUILD_DIR=/workspace/scratch/461b3ecd9c22/build
- shared timing/build lock /tmp/nazo-state-round5-timing.lock

The guest exposes EPYC7763 and logical CPUs0–8. Physical topology, quota and
host exclusivity are unknown; hardware PMU returns ENOENT. Do not convert
software clocks, guest instruction profiles or shard trends into exact physical
cache/lock/coherence cycle attribution. No further test expansion is planned.
