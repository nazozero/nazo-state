# Session E: bounded A integration review

This packet preserves three separate observations of A's PR #158 integration. The latest bounded source check proves that all four original E JSON/KNN leaf files are present at `e2bdf516a56862c7798bd9b96a7ad15668a1517a`, and that the two identified E-related capability-fixture corrections are present. It does **not** establish that A's combined 13-case matrix passes. The latest recorded run snapshot was queued, with no conclusion.

The earlier source review and actual failures are retained. No Rust build, product execution, benchmark, new workload, source modification, or CI retry was performed for this review. A owns the integrated branch, shared fixes, and combined runtime matrix.

## Immutable sources and observed times

All observation times below are UTC on 2026-12-11. The original 63ff review time is retained from the review ledger; the other two clock responses are also archived.

| Stage | Exact commit | Exact tree | Observed UTC | Scope and result |
|---|---|---|---|---|
| Initial A port | `63ff75ec94f43473c6c7fe9829adb04473638aea` | `4014857aec93682e7940b0fd65048d4349f73ab8` | 14:26:51 | Scoped source-only review found no concrete port error in the inspected subset. This was not a consumer-closure or runtime pass. |
| Follow-up closure fixes | `073d79de2caec248c02a754dd0278ccfff4850d7` | `3e0fb59ae77222db26ff1052e142f057f71c7551` | 14:38:04 | Bounded source delta plus completed external CI: 5 of 13 capability jobs succeeded; 8 failed. |
| Latest bounded E check | `e2bdf516a56862c7798bd9b96a7ad15668a1517a` | `18094a62d4f5104cdb11dd8d819a94f30450646c` | 14:49:22 | Four E leaf blob identities and two fixture corrections verified. Run 48805100556 snapshot: queued, conclusion null. |

A's announcements: [63ff](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7623048438), [073d](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7623480900), and [e2](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7624051154). A's 073d comment reports failures in the first 63ff CI run 48799076819; this packet does not independently re-audit that first run.

## 63ff: E port ancestry and retained capability contract

The archived comparison of E `ef94acbc0f3a0d877c6518db33ef724d8eb6852d` to 63ff reports `ahead`, 56 commits ahead, zero behind, and merge base equal to ef94. This is ancestry evidence for that E port. Three core port components also have identical Git blobs:

| Component | ef94 path | 63ff path | Equal Git blob SHA |
|---|---|---|---|
| Service admission | `crates/nazo-state-server/src/indexing.rs` | same | `a587e2c9b5de73c4bd8bb4314110eddb4e97fcca` |
| Native opaque catalog | `src/native/catalog.rs` | same | `8ce6810bc88a89fbb73cdc9582a85fadcba0bfab` |
| Search RDB implementation | `crates/nazo-state-server/src/replication/rdb/search.rs` | `crates/nazo-state-server/src/rdb/search.rs` | `79137b5d9572d0778bf97d95a44793273e68fd98` |

The scoped source review checked these relationships:

- **Feature edges.** Service `json` enables `nazo-state/json`; service `search` enables `nazo-state/search`. The service's core dependency disables default features and explicitly enables `fixed-clock` and `key-watch`. Core Search implies core JSON and key-watch; that dependency union does not itself enable public service JSON commands. Service cfgs still determine public command availability, the JSON RDB codec, and protected opaque mutation admission.
- **Neutral persisted views.** `EngineSource::with_engine` supplies `PersistedView`; TCP persisted owners and Embedded borrowed views use the shared implementation. The reviewed indexed, byte, borrowed, and batch mutation paths retain the E service admission helpers. Search-off raw operations do not acquire an unguarded independent-put path merely because another consumer enables core Search.
- **Neutral RDB.** Search-off auxiliary import and opaque catalog/metadata snapshot export fail explicitly rather than discarding unsupported data. The public JSON codec remains service-JSON gated. Moving the Search RDB module out of Replication preserved its blob exactly.
- **Expiry fixtures.** The raw fixture's relevant adaptation changes replica-mode toggles to `native_set_expiry_pause(u64::MAX/0)`, with state assertions and comments. The expiry fixture retains all ten test names; only its two Lua-dependent tests receive Lua guards. Ordinary Direct/MULTI, native scope, physical ownership, flush, and reopen controls remain in the inspected source. This is fixture-preservation evidence, not a new persistence run.
- **Search and Cluster.** Public distributed routes, command inventory, coordinator/RPC entry points, and transaction planning require Search and Cluster. Local Search representations and rendering remain available. The subsequent 073d delta further closes remote-only internal consumers, as described below.

The 13-case workflow declaration was inspected, including requested reduced capability sets and the core-Search union case. Source review of its declaration cannot guarantee every downstream test consumer compiles, as the later 073d run demonstrates.

Exact source URLs, returned Git blob SHAs, and full fetched source receipts are listed in `review.json` under `sources`. The archive contains the original compared files, including both sides of each identical-blob pair.

## 073d: bounded source delta and actual failure evidence

The [63ff-to-073d comparison](https://github.com/nazozero/nazo-state/compare/63ff75ec94f43473c6c7fe9829adb04473638aea...073d79de2caec248c02a754dd0278ccfff4850d7) contains three commits. In the E-related scope it fixes the opaque pipeline path's reference to the actual `_key` parameter, guards Lua-only scope watch hooks, renames the all-modules-off RDB local to `_id`, and gates remote-only Search constructors, fields, variants, decoders, and distributed reducer consumers by Cluster. Local query shape/rendering and total, prefix-limited, timeout, and deadline metadata remain available. The Cargo edges, neutral `PersistedView`, E indexing/native catalog, and raw/expiry fixture files were unchanged by that delta.

Actual run [48801719725](https://github.com/nazozero/nazo-state/actions/runs/48801719725) was observed completed with failure at exact head 073d, attempt 1. It was created at 14:22:55 UTC and last updated at 14:34:59 UTC. All eight failed capability jobs failed step 6, **Run the complete service suite for the selected capability set**. Their later feature-verification steps were skipped; those cells must not be reported as successfully verified feature closures.

| Failed capability | Job ID | Observed failure | Attribution boundary |
|---|---|---|---|
| minimal | 150041221747 | `-D warnings`: unused `resp::quoted_args`, `resp::command`, and `resp::quoted::fields` | Shared consumer closure |
| without-cluster | 150041221814 | E0599: missing `RoleView::upstream` in follower tests | Replication/Cluster test closure |
| without-json | 150041222099 | Lua `COMMAND COUNT`: actual `:436\r\n`, expected `:461\r\n` | Catalog fixture omits ReJSON feature filtering |
| without-lua | 150041222125 | Memory `OBJECT FREQ` fresh: actual `:11\r\n`, expected `:9\r\n` | Separate Memory contract; not attributed to E |
| without-search | 150041222152 | `-D warnings`: unused `expect` import in `tests/protocol/json_capability.rs` | Concrete E JSON fixture closure |
| without-replication | 150041222262 | `-D warnings`: unused `RejectScope`, `session`, and `command` in transaction test support | Shared test consumer closure |
| core-search-union | 150041222429 | Lua `COMMAND COUNT`: actual `:391\r\n`, expected `:461\r\n` | Catalog fixture omits ReJSON and Search feature filtering |
| without-json-and-search | 150041222520 | Lua `COMMAND COUNT`: actual `:391\r\n`, expected `:461\r\n` | Same catalog fixture omissions |

The five successful capability cases were default, without-vector, without-timeseries, without-probabilistic, and without-sentinel. Separate correctness, release-correctness, and Replication-union jobs succeeded; optimized-correctness and native-service were skipped. Those successes do not override the eight reduced-capability failures. The release result is evidence for its stated ThinLTO/service-CGU128 configuration, not a benchmark for an all-default CGU1 configuration.

All eight failed jobs have exact bounded decoded log excerpts in the archive. `review.json` records each original job URL, original decoded log length, excerpt line bounds, and archive member. Compiler errors and panic values are preserved; these are not full workflow logs.

### Exact count-model explanation

The old Lua fixture filters scripting, vectorset, timeseries, and probabilistic commands but omits ReJSON, Search, Replication, and Cluster capability filters. Static recomputation uses the immutable 073d command documentation blob `2f171369cadcc9a764badfcf5ee77537b4b82995` and catalog blob `3d6f6ff909e9261cea9b96aab2b42da36ab52e95`, together with the declared service feature sets:

| Case | Old fixture count | Feature-closed count | Omitted inventory filters |
|---|---:|---:|---|
| without-json | 461 | 436 | 25 ReJSON commands |
| core-search-union | 461 | 391 | 25 ReJSON + 45 Search commands |
| without-json-and-search | 461 | 391 | 25 ReJSON + 45 Search commands |

The independent inventory calculation matches the actual panic values. It does not replace the oracle with hardcoded observed totals. `verify.py` recomputes these counts from the archived JSON inventories without executing the product.

The `expect` import has two legitimate consumers: the JSON-off absence test and the JSON-plus-Search linked test. Its correct consumer guard is `any(not(feature = "json"), feature = "search")`; a Search-only guard would miss the first consumer.

## e2: exact four-file integration and source corrections

The [073d-to-e2 comparison](https://github.com/nazozero/nazo-state/compare/073d79de2caec248c02a754dd0278ccfff4850d7...e2bdf516a56862c7798bd9b96a7ad15668a1517a) supplies the integrated blobs below. Each equals the corresponding original E commit's API file receipt:

| Path | Original E commit | Original and integrated Git blob SHA |
|---|---|---|
| `src/native/json.rs` | `7f65b24ea6a9fffc1456b3972470570995577a36` | `56c252cad9c6848a0b5180ba2bf2ea6ca9257b62` |
| `src/native/json/selection_tests.rs` | `7f65b24ea6a9fffc1456b3972470570995577a36` | `468186fdbbd7a9b391998fd5347b112dcdfbe844` |
| `src/native/search.rs` | `1395340ae7d4c9235f27a489a42c68c9feec4766` | `608d76cced803b497b09db3bc242cb4d2f859802` |
| `src/native/search/vector_selection_tests.rs` | `1395340ae7d4c9235f27a489a42c68c9feec4766` | `5fe6a6a8f63aa94a977747d689191461ce5c5242` |

This proves leaf file identity. It does not assert ancestry of the standalone JSON/KNN commits. In particular, e2's Search file equals exact 1395; scalar and in-place cosine successors are not inferred to be adopted, and no combined performance benefit is claimed.

Two corrections were checked directly in full e2 source receipts:

- [JSON protocol fixture](https://github.com/nazozero/nazo-state/blob/e2bdf516a56862c7798bd9b96a7ad15668a1517a/crates/nazo-state-server/tests/protocol/json_capability.rs), blob `2067ab04da3265650da6f64066c927e3fa633c8b`, now guards the separate `expect` import with `any(not(feature = "json"), feature = "search")`.
- [Lua protocol fixture](https://github.com/nazozero/nazo-state/blob/e2bdf516a56862c7798bd9b96a7ad15668a1517a/crates/nazo-state-server/tests/protocol/lua_capability.rs), blob `3df4b93c98f07fa98b164d0b28e865fa2e3ab0a2`, now filters ReJSON, Search, Replication, and Cluster capabilities and still derives `expected_top` dynamically.

A's e2 announcement describes eight closure fixes and other sessions' integration. This packet only checks the four E identities and the two corrections above; it does not independently approve all other changes or claim all eight failures resolved. The single observed [run 48805100556](https://github.com/nazozero/nazo-state/actions/runs/48805100556) API response has exact head e2, status `queued`, and null conclusion, although A's comment called it running. No later run outcome is included.

## Packet contents and offline verification

- `review.json`: structured immutable refs, source receipts, staged findings, complete job outcome ledger, exact failure values, and count-model inputs.
- `raw-records.tar.xz`: 47 records: 16 API/clock/normalized-response records, 23 full source receipts, and eight bounded log excerpts. The archive is 176,892 bytes, SHA256 `f438e751c3707c88b489cb4f875d1b6d40f9ba87dcc44e782b2f8f57f5346abf`.
- `raw-manifest.json`: exact member names, byte lengths, SHA256 hashes, source URLs, and provenance. The archive retains the collected decoded source/API/log content. It is a new deterministic archive, not an original GitHub artifact ZIP or a byte-identical HTTP transport capture.
- `verify.py`: standard-library-only offline consistency checks. It opens the archive in memory without extraction, verifies all member hashes, recomputes 23 Git blob identities, checks ef94 ancestry and the three identical port components, verifies four original E leaf identities, checks the 073d job counts and failure-excerpt coverage, recomputes the count model, and checks the two e2 source guards.
- `verification.json` and `package-manifest.json`: local offline verifier result and final packet file receipts. They are evidence-package validation, not product validation.

Run `python -B verify.py` from this directory, or use its absolute path. No network, compiler, server, or product tests are involved. The successful result reports 47 raw members, 23 Git blob receipts, four equal original E leaf blobs, and the preserved 5-success/8-failure matrix.

The appropriate next integration step is A's actual combined capability matrix on its exact intended head. This packet closes the bounded source handoff and retains the prior failures; it does not substitute for that gate.
