# D mixed embedded gate audit — 2026-12-11

This directory freezes the actual results for product `d567519f7defc548a15f54d1ed302cc69a675e8c`.
No product code, build, benchmark or test was executed during the audit.

## Exact observations

- Dedicated run `48789452506`, job `149998319069`, **failure**. All six requested exact invocations actually ran: all-features three pass; no-Lua Search and Patch pass; no-Lua Memory fails.
- Original artifact `16525036114`, ZIP **3,072,456 bytes**, SHA256 `f28065a4fd34d446ded84521f842fa9c48b54b9c57674a70eace0a2058ca2965`; 583 ZIP members, 580 indexed evidence files, 486 retained source files. ZIP CRC and every indexed/source byte count and hash were independently verified.
- The no-Lua Memory failure occurs after ordinary `TTL`, `PTTL`, `EXISTS` and `TYPE`: `OBJECT FREQ fresh` returned `:11\r\n`; the retained assertion expected `:9\r\n`. The assertion was not changed.
- No-Lua actual server features are `probabilistic,sentinel,timeseries,vector`; all-features additionally contains `default,lua,research-uring`. Both use O0, debug info 1, debug assertions and overflow checks. No-Lua strict Clippy actually passed. Source retention now includes six no-Lua and three all-features generated catalog/metadata files from actual Cargo OUT_DIRs.
- Ordinary run `48789452465`: correctness `149998318593` and default release `149998319097` succeeded; optimized correctness and native service were skipped. Raw correctness log contains **141** target/config test summaries, all zero failed. Each of the three mixed test names occurs once as an actual `ok`; this does not make the failing dedicated no-Lua configuration pass.
- The release job actually reports 27 Linux admission controls; its raw service, Write-fault, bounded-fault and directory-sync receipt archive is preserved separately. Native fault executables were built under the test profile; their results are not promoted to ThinLTO proof.

## Static source attribution

`Memory` implements both `Engine::expiration` and `Engine::ttl` by calling `entry` without an `AccessNoTouch` scope. The corresponding default Engine methods and transaction Engine implementations already protect these metadata reads. Ordinary TTL/PTTL route through `expiration`; thus the two ordinary reads explain the observed two frequency increments while the existing Lua transaction fixture retains nine.

The complete `memory.rs` is byte-identical at local HEAD, eager parent `1267f682`, prior base `3207c15d`, and current PR `ff77e624`: SHA256 `b34c6debcec68a66d3e8cd94ac438015b8f808c212a1b969151ff4255fc61a4f`. This is an inherited ordinary Memory-path inconsistency exposed by the new test, not evidence that optional Lua changed Memory production source.

The proposed independent fix is to preserve the existing expected nine and restore the same no-touch scopes to the two Memory overrides. Parent/candidate execution with an identical ordinary-path oracle is still required; no such new execution is claimed here.

## Audit and limitations

`audit_mixed.py` independently reproduces **2,840 checks, zero errors** in `independent-mixed-ci-audit.json`. `.v1` preserves the auditor's initial mistaken assumptions that all-features omitted `research-uring` and that each mixed test appeared twice in the ordinary log. Both were corrected using the retained Cargo feature declaration and actual log; product bytes and observations were unchanged.

All three complete downloaded job logs, both original ZIPs, extracted evidence and original failures remain present. Test executable hashes are retained runner observations; this artifact does not contain ELF bodies and the audit does not claim to hash them locally.
