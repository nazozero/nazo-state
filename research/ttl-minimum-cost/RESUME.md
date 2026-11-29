# TTL minimum-cost research — Issue #50

Updated 2026-11-30 (Asia/Shanghai). Branch `research/ttl-minimum-cost-20261130`, draft PR #54. Do not merge main or modify F's active branch.

## Fixed lineage

- Main Baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
- F7 parent: `ac8f72426d1563c524b933df5c50b9980f461033`.
- Inherit P7 `8250e7456092ccb880f4ef38478255d44b47d9f5` and Q7 `934fb464bcb800d6c4445d6ec83d191ff4fdcc5e`.
- C1 source: `7eb44e102a1e58f635c2f2cd539dae6bbca9cd10`.
- C2 source: `19ee95ebb1a274c96261f2b2abdab6cefc2b778e`.
- Final API-only C3 source: `30c0b49348c69b36f74a5bd006098730a9633ca1`, tree `20bf7ccf984b73adb645071f88c5fd07f6d7d170`.

Exact Rust 1.100.0 / edition 2024. Store SHA-256 `3d13ca99fc29129b875f628bd339b02075389a9c5920913beb959d6d76055a31`; Durable SHA-256 `c0903e0069c1342e9cd12eace59e5051f9d2274727f88f78adeef6737667186e`. No further production or harness edits planned.

## Final adoption decision

Retain only native/durable `set_expiration` and its private before-publication hook: 71 new production lines plus 17 unit-test lines, zero original F7 line deletions or replacements. Deleting the three insertion blocks restores both files byte for byte to F7. Preserve non-Clone ownership, exclusive monotonic TTL, same-shard locked summary repair, atomic transactions and synced-before-publication. Durable emits full Put or Delete for elapsed new deadlines; no TTL delta, index, shared clock, counter or background runtime.

C1/C2 clock/transaction/sweep combinations are not adopted. Keep all favorable and adverse observations; do not assign their payload ratios to final C3. No-TTL point reads already avoid clocks. Relative TTL still costs the caller's clock. Extension/cancellation still leave possible stale-minimum scan debt.

`adoption.patch` applies to exact F7 and contains only two production files and required native/durable tests. Independent apply-check, actual application and four-file byte comparison pass. Patch SHA-256 `509521ff047da2e475d8d0f7f2d7eac3316ccd310d402dc7d73d5a441ec07cd9`.

## Completed — do not repeat

- Historical #5/F/P/Q experiments are completed inherited evidence; do not replay them.
- C1 full paths 408/408; mature controls 135/135; C2 full paths 348/348. All 891 rows, 4728 summaries and 801 exact distributions independently pass. One optional C1/control trace replay already passed; do not repeat it.
- Final root fmt, strict Clippy, no-default, all-feature debug/release pass. Added native 5 and durable 8 cases pass in both modes. Disk-full build logs retained; only interrupted gates were rerun after moving own reproducible target.
- C3 remote main CI, Round7, TTL controls and CPU diagnostic all pass (`audit/c3-ci.json`). Diagnostic success is not PMU certification.
- External harness fmt/Clippy/5 tests/release plus 36 tiny correctness diagnostics pass. Tiny timings are not formal evidence.

## Final campaign completed

`results/external-c3`: 108 processes = 3 engines × 2 payload sizes × 3 operations × 2 phases × 3 repeats, 8192 keys, 400000 throughput actions / 100000 latency actions. Relative-TTL wrapper clocks and real Kevy public facade costs are charged. Cancel/rearm is two calls per action; ttl-query is remaining milliseconds through the existing native update/Keep route versus public ttl_ms. Complete payload/return-class/TTL state and queue checks apply. No cross-engine durability claim.

The campaign completed 108/108, with actual measurement at 01:22:39–01:22:51 Asia/Shanghai, after both coordination disclosures. Independent audit passes all 900 summary entries, 54 exact histograms, 5.4M latency samples, 27M actions and 36M paid API calls. Total new formal observations are 999/999. No benchmark remains running or queued; do not start or replay one. Final interpretation and F integration unit are in REPORT.zh_CN.md and HANDOFF_TO_F.md. Keep PR draft for F review.

## Coordination correction

Other studies disclosed earlier unlocked work. Our cooperative lock did not exclude those processes. `COORDINATION.md` records exact known windows and source comments. Earlier elapsed-time ratios remain descriptive shared-guest observations, not proven patch-causal effects. Exact work counts, state checks and byte-level source evidence remain distinct. Final C3 queued after #51 but before the P8 comment, and actually ran after both corrections; #35 physical exclusivity/topology/PMU remains unproven.

## Publication state

Raw observations are losslessly gzipped; no target/binary artifact enters git. Artifact publication is a later commit with unchanged C3 measurement inputs. Shell git fetch works; authenticated writes use GitHub Git Data APIs with an expected-SHA ref update. Completed gzip blobs are verified against local Git identities:

| results path | Git blob |
|---|---|
| full-paths-c1/runs.jsonl.gz | `93c415b55e042793599bfc834cd95f848284235d` |
| controls-c1/runs.jsonl.gz | `9c646f11a025cb7c77985320a4ab7a9ab5d0e1ab` |
| full-paths-c2/runs.jsonl.gz | `3afa230910b35b8a351d009da553168443243c22` |
| external-c3/runs.jsonl.gz | `54c4a111b415a4811f2d76be7deb01f534dd9be4` |

All research is complete. Source/correctness proofs and descriptive timing observations must remain separate; do not reopen broad algorithms or repeat matrices without a new concrete hypothesis. Final new-source C3 ELF SHA-256: `e5557561bbd4584d251f4723d33de359a07fe9d567b4d3eedfdcf4504f5144cc`. Final C3 raw JSONL SHA-256: `80bf914068d56ee268254bad4f91a7b58d040fb1f9f0344f94e2244c9fa599c9`.
