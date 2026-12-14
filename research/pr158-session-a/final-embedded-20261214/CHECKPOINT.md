# Session A — final embedded integration and acceptance

2026-12-14. Integration, correctness gates and the frozen performance measurements are complete. The integrated mechanisms materially improve several paths, but the results do **not** establish global Pareto dominance or eliminate every embedded performance regression. The remaining differences below are retained as unresolved, not marked passed.

## Final source and gates

- PR #158 head: `4ab8844f63080921cc07bcda36015f730e0e8563`; tree: `e0695906686b3a4843bc5e0ef6bbafac50957b7a`; branch: `feat/redis-capability-modules`. Main remains `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`. Original PR reference: `6b432b0065d52438a7c7817c4109a61039243807`.
- All changes are ordinary single-parent fast-forwards. PR remains open/draft and unmerged. No main/H-branch modification, new PR/researcher, force push, rus/hpi use, user-machine Docker or TCP investigation.
- Final exact-head [Engine CI](https://github.com/nazozero/nazo-state/actions/runs/49201649353): **19/19 jobs succeeded**. [Redis 8.12.0 behavior](https://github.com/nazozero/nazo-state/actions/runs/49201649408): **succeeded**. Both workflow records are completed/success and identify the exact final head; includes Windows, macOS, optimized correctness and all capability combinations. See `final-ci-receipt.json`.
- Independent integrated fixed-clock/search library: **283 passed, 2 pre-existing ignored**. H56 six accounting/ownership concurrency controls ×12: **72/72**. Corrected physical oracle, search and non-search configurations ×12: **24/24**. Prior byte-memory/database/storage-capacity integration controls:12 passed; opaque-catalog GETDEL:2 passed. Logs and unsuccessful setup attempts are in `local-correctness-evidence.tar.gz`.
- Final product source manifest:2846 entries, checked before compilation and by CI. This existing A evidence branch has an older product tree; it is an evidence/checkpoint destination, **not** a branch to merge back into the product.

## Effective adoption

| Integrated commit | Source work | Effective changes and review boundary |
|---|---|---|
| `e8708cc5b0f88b129fca03f1e0c6f8d15989710c` | H48/H51/H52/H53, through `43a87f8b` | Keep guards/lookups through installation; proven-vacancy insertion; separate key directions; bounded allocation phases; validated GETDEL ownership transfer. H49/H50 diagnostics are not separate production patches. |
| `62f751a0c3bbca8807f9d4c4b2b2712fbf61aff2` | H54 `6ae59a02` | Table/Rows grouping and lookup order; actual destination bucket restores deadline/access/no-evict metadata after widening/growth. No extra state or deferred release. |
| `5e28b7b9680d5e3575ee08f8d9ac342bcaf06f7b` | H55 `1534e0a1`, H56 `4d0aafa5` | Spend real released-byte credit; redistribute released balances under the existing phase lock within an already observed peak; take the actual mixed compact/heap owner. Added full physical-cycle control. |
| `07d4099eb56a0d6db61341f688e6f6c80d63d55b` | A test portability correction | Permit legitimate hash-table capacity changes in the physical oracle; still reconcile physical allocation/payload/keys and the independently established peak. No runtime change. |
| `4ab8844f63080921cc07bcda36015f730e0e8563` | H57 `7ec9c834` | Owned MGET decodes directly into the final Vec within the same native_read_many snapshot; removes pre-scan/intermediate decoded views. Borrowed mread retains its required view. |

Only effective core/test deltas were applied. The H branch's older server tree was not copied over A's newer service/tracking/admission/teardown changes. The changes remain Rust and preserve unified storage and the existing durability contracts. H58 lock experiments and H59 GET-length prediction have explicit hot-key/mixed-workload counterexamples and are not adopted. H59 confirmed no new production patch was awaiting integration.

## Independent correctness reasoning

- Key insertions and removals accumulate separately with saturation/overflow correction; an observation does not infer stability from a cancelling net count.
- During a release phase the represented allocation is `B - sum(r_i)`, where release balances are nonnegative. Folding another lane's balance r decreases both B and that balance by r, preserving the total. Growth n exceeding local credit r_k consumes r_k and increases B by `n - r_k`, so the represented total rises by exactly n. This is allowed only inside an already observed peak; otherwise normal closure handles growth. Partial redistribution remains conserved if the final lane CAS loses.
- Phase open/close serialize without taking row locks. Sealing a lane precedes folding it. Scalar additions racing the transition are incorporated by the final RMW before their publisher returns; they are not overwritten. Thread-local hints and lane sharing never establish object ownership. Usage/admission reads close the active phase; decreasing phases preserve the prior high point.
- GETDEL validates and removes under the same exclusive guard. Wrong type, rejection or unwind precedes removal. The actual compact/heap allocation is charged. Deadline/access/watch/catalog/indexed/persistent paths retain their required tracked/journaled fallback. Returned-owner destruction is included in the complete-cycle measurement, not deferred off the measured path.
- H57 still invokes native_read_many once and copies all returned strings while that snapshot is held. Empty/missing/non-string/escaped values and duplicate keys preserve ordering and semantics; duplicate returned values have independent ownership. Backend errors propagate unchanged. No lock, publication or TTL contract changed.
- Complexity cost remains explicit: eight padded allocation lanes, one phase mutex and thread-local hints; about520 bytes fixed overhead per instance versus H52, not the total change versus main. Closing/querying phases has bounded eight-lane work and can contend. H54–H57 add no further allocation fields or background workers.

### Retained failure and corrected oracle

The first H56 macOS CI failed a newly added test assumption that hash-table capacity could not change during repeated removal/reinsertion. Physical reconciliation had already passed; allocated/peak legitimately rose by2080 bytes while keys/payload stayed equal. The corrected test first establishes a real four-times-larger high-water population, removes extras, permits legal table-capacity changes, and still verifies exact physical allocation/payload/key accounting plus the preserved real peak. Both the failing log and subsequent actual macOS success are retained. The final CI is green; the earlier failure was not relabeled.

Two unchanged original-PR default-release builds on the smaller9.7GiB executor were SIGKILLed; no performance windows were measured there. Independent hap with16GiB resolved the build-resource issue without modifying release settings. The first added H54 cycle-driver link failed E0463 after main replaced shared dependency artifacts; no measurement ran. H54 was rebuilt before linking that control. These failures and earlier canceled test builds remain in the evidence. Former A's816-window panels remain disqualified because of foreign compilation/benchmark interference and are not reused.

## Final default release evidence

`final-default-release-evidence.tar.gz`: **300727 bytes**, SHA256:

`33593c0f0dbe106255f5310129ec76af9e6a72866b430e9868667ce1a2dab1ad`

All **1182 indexed members** were checked. Local recomputation exactly reproduced every CSV, summary JSON and Markdown output for all three panels. All **1104 formal windows +15 smoke windows** passed returned-value/end-state checks and the visible-process isolation check. There is no claim of exclusive physical-host ownership. All samples, including adverse results and A/A variation, are retained. See `final-verification.json`.

Final executable identities:

- Full server: `947d81d116acbbc8f496a04fcae38598f436d809b59c7c65b75d4360991b9cd5`.
- Core rlib: `c38596decacd5d7d2081a88282d16f691d8f5bf0bf41cb823aa8aff386857813`.
- All native/ownership/commands/lifecycle/cycle driver hashes, compiler features and link commands are in the archive receipts. The measured candidate is the exact final4ab commit, not H's independent build.

### Build and measurement contracts

- Independent CNB hap, Linux, Rust1.100.0, full default product: `cargo build --release --locked -j1 -p nazo-state-server --bin nazo-state-server --message-format=json`. Unmodified O3/ThinLTO/cgu1/debuginfo1, no inherited RUSTFLAGS/profile overrides. Serial Cargo and disabled build pipelining change scheduling only. Final build754.48s, driver links344.46s, cycle link9.77s; every owned compiler/linker completed before timing.
- Actual default feature sets are preserved. Original/current PR uses the full default service capability union; main retains its smaller historical default. This measures default-product cost. Performance drivers use **Memory mode**. Persistent correctness is covered by tests/CI; this turn does not add WAL Write/Sync throughput measurements.
- Worker CPUs183–186, controller190. CPUs184/185 are SMT siblings, so four callers are four logical threads, not four independent physical cores. Every arm uses the same affinity.
- Six deterministic randomized/reversed rounds, seed15853142026. Statistics are medians of within-round ratios; absolute medians use a different calculation and their quotient need not equal the paired ratio. There is no A/A subtraction or speed-based filtering.
- Native/ownership P99 samples one full validated call per16 calls, rotating the sampled position. Cycle P99 samples one entire GETDEL/validate/drop/SET pair. Commands/request P99 measures a16-command batch; lifecycle P99 measures16 complete connections, with32PING commands per retained connection. No batch percentile is divided or relabeled as per-call latency.
- CPU is process CPU time per completed unit. PSS/RSS is post-window whole-process memory including values, sample arrays, allocator state and mapped code; it is neither solely engine-owned allocation nor process peak RSS.

| Panel | Cells/windows | References and workload |
|---|---:|---|
| `final-RESULTS.md` |44 /912 | Main6b95449d, original PR6b432b00, exact original-PR A/A, final4ab. Native/ownership have all four arms; commands/request/lifecycle omit main because it lacks that API. Native uses64 keys/caller and256 shards; MGET returns4 values/call. Insertion/prefilled GETDEL uses262144 keys/calls per caller. One/four callers;64B/4KiB/16KiB; variable SET alternates size and size+1. |
| `final-cycles-RESULTS.md` |6 /144 | Main, **H54 integration62f751a0** and its exact A/A, final. Each caller has1024 keys,8192 warm-up and1048576 measured pairs. Equal64B, alternating64B/4KiB, or initially skewed64B/4KiB, one/four callers. Throughput counts complete pairs. |
| `final-mget-RESULTS.md` |2 /48 | Main, **H56 runtime5e28b7b9** and its exact A/A, final. One/four callers, four64B values per call. The actual07d default build previously proved byte-identical to the H56 measured inputs. |

Raw SHA256: original `d5c4dc9633a981de38b504f496a83d21e3e1fe7296762ef4509adcf8b1dd7d51`; cycles `88f8837c6b34ac350b44df2164ac311080561d6981ea1c745543aa25e998d647`; direct MGET `b21a617597a454a42f50b9d5d90082a3cea41830def52f13b367f9b73ff082ef`.

## Final measured changes

Four callers; comparison is final versus **original PR6b432b00**, except the explicitly labeled last column.

| Operation | Throughput | CPU/call | P99 | Throughput vs main |
|---|---:|---:|---:|---:|
| New-key insertion64B |+43.97% |−31.65% |−6.23% |−6.15% |
| Prefilled GETDEL64B |+36.42% |−22.00% |−15.31% |+0.96% |
| Native SET64B |+4.64% |−1.98% |−0.45% |+9.20% |
| Native SET4KiB |+1.81% |−1.60% |+0.24% |+5.07% |
| Variable SET4096/4097B |+2.67% |−3.19% |−2.08% |−1.26% |
| Native GET4KiB |+1.14% |−0.77% |−1.73% |−0.67% |
| MGET, four64B values |+1.42% |−0.47% |−3.33% |−4.14% |

Complete equal64B cycle/four versus **H54**: throughput+49.58%, CPU/pair−32.30%, P99−42.42%, all six throughput pairs improved. Exact-H54 A/A throughput−1.87%. Initially skewed mixed-size cycle/four versus H54: throughput+21.39%, CPU/pair−17.73%, P99−19.49%, all six throughput pairs improved. These are measured combination results, not sums of H's separate gains.

Direct H57 versus **H56** MGET: throughput+2.70% single /+1.52% four callers; CPU/call−2.62%/−1.39%; five of six throughput pairs improved for each. Observed P99−11.69%/−1.84%, but the single-caller A/A P99 itself changed−9.31%; do not attribute the full tail difference to H57. Its fixed-state complexity did not increase; the intermediate decoded view was removed.

### Remaining adverse results — not marked passed

- Native64/65B variable SET versus main: throughput−4.55% single and−7.80% four callers. Four-caller CPU/call+9.24%, P99+7.14%, P99.9+13.64%; all six throughput pairs adverse.
- Complete equal64B cycle versus main: throughput−18.15% single and−7.31% four callers, CPU/pair+22.18%/+11.37%. Four-caller P99+28.06%. The strong H54-to-final gain does not eliminate this remaining main gap. Initially skewed single cycle also remains−7.29% versus main.
- New-key insertion versus main remains−4.95% single /−6.15% four callers. Four-caller CPU/call+5.10%; every four-caller throughput pair is adverse, despite the large recovery versus original PR. Single-caller P99.9+40.63% is retained; A/A also shows substantial tail variation.
- MGET/four versus main is−4.14% in the original panel and−2.89% in the direct-parent panel. H57 improves over its parent but does not establish main parity. Single-caller Native GET/mix also retain−2.39%/−3.73% throughput differences.
- The **in-process RESP request API** is part of embedded acceptance, not TCP: four-caller GET versus original PR is−6.09% at64B and−5.01% at4KiB, CPU+4.63%/+3.69%,16-command-batch P99+6.07%/+3.94%. All six throughput pairs are adverse. Single request GET4KiB is−3.94% with batch P99+8.97%. Do not hide these under the deferred TCP scope.
- Command API single mixed20 has16-command-batch P99+14.02% versus original PR despite throughput+1.40%. Four-caller command SET16KiB throughput−3.22%; command GET/mixed20 also have adverse cells. Every cell is in the full CSV/Markdown reports.
- Alternating64B/4KiB cycle/four versus H54: throughput+9.71%, CPU/pair−14.23%, P99−10.52%, but **P99.9+37.25%** (absolute median16.635µs versus12.055µs). Exact-H54 A/A P99.9 is itself+20.64%; preserve this uncertainty and do not certify no tail regression. Against main this cell has improved tails, which does not erase the H54 comparison.
- Visible-process isolation does not remove scheduler/allocator variation. Maximum aggregate thread runqueue waits were135.47ms original,37.81ms cycles,34.20ms direct MGET. Original-PR A/A single prefilled GETDEL throughput is−5.07%;16KiB GET/four A/A P99.9 is+45.27%. All windows remain; these controls limit attribution rather than justify deleting adverse results.

### Memory and complexity

For single-caller Native GET64B, process medians are:

| Version | PSS KiB | Anonymous PSS KiB | File-backed PSS KiB |
|---|---:|---:|---:|
| Main |2931 |2360 |573 |
| Original PR |4126.5 |2524 |1603 |
| Final |4098 |2528 |1570 |

The final case is about1.14MiB above main and about29KiB below original PR. Most of the main difference is file-backed mappings; anonymous memory also increases. Component medians need not add exactly to the median total. Larger ownership panels retain allocator/driver effects; they are not pure database-footprint measurements. The approximately520-byte H53 instance cost and phase-lock/query contention remain real tradeoffs. No whole-engine memory reduction or all-metric dominance is claimed.

## Evidence and completion boundary

- Final: `final-default-release-evidence.tar.gz`, `final-verification.json`, `final-ci-receipt.json`, and the final original/cycle/MGET CSV and Markdown reports. Outer Markdown copies add explicit reference labels; CSV copies only normalize line endings. The archived raw analyzer outputs remain unchanged.
- Prior independently completed H54: archive SHA256 `2428e1c222fd159737b3f9d20b0f2d42cc9e1210ed4594996eac625da26bb442`,912 windows. Prior H56: `b8c5349548c3229c0557cefbc8759800129c3a93d1102f238ec50e9f47050c2a`,912+144 windows. Neither prior dataset is substituted for the final measurements.
- Test-only07d release identity: `h56-release-identity.tar.gz`, SHA256 `7605bdfa197d4bea2b8b6cc2b9c53c7f0fc01d42cac72e07ea8e2c2e9a941231`. H56 server/core were byte-identical at07d and all measured drivers matched. Its actual default Cargo build passed with fresh cached artifacts. The original H56 cycle Markdown heading accidentally said44cells; its plan/summary/data correctly have6, and the final analyzer fixes that heading.
- A's independent hap controller completed all work; no acceptance job or measured window remains pending. Full source/controller/compiler identities and failure recovery records are retained. After this evidence is pushed, the A-created temporary environment may be closed.
- This turn ends with the effective changes integrated, exact-head correctness/CI passed, and the measured benefits and unresolved regressions recorded. It does not merge the PR, modify main, start new researchers, investigate TCP, or adopt H58/H59 counterexample-bearing experiments.
