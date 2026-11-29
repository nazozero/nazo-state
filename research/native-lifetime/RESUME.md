# Recovery checkpoint

## Latest completed state — C4 data and audits, 2026-11-29

**Read this section first.** C0–C3 below are chronological recovery history;
their old “next” commands are already finished. Do not rerun parent campaigns
or overwrite any existing receipt to restore this work.

- Active independent branch: `research/33-native-lifetime-round5`.
- C4 implementation/test freeze: `d48efac4d9cd8680fefe8e925ee2285ef158db4e`.
- C4 machine-code/smoke gates: `788f2c587357c3a50db4fd7ca2322d5f4e1a2538`.
- C4 fixed-count data: `60ead124fec55976731a45b2a0e3c65244dca29c`.
- Both C4 datasets fixed: `2551d66e1635c1d422e3e094dbc27f86b23fd82d`.
- C4 arithmetic audit checkpoint: `49869dabe17e96b02232cbd8f3b3feb538220005`.
- Complete reviewed C4 report and artifact audit:
  `c5311d1e2155723891f223b3983b44a75586ca7a`.
- Latest full explanation: [REPORT.zh_CN.md](REPORT.zh_CN.md); source/data/review
  map: [README.md](README.md). Issue#33 records the latest pushed documentation
  checkpoint, without a self-referential commit hash inside its own tree.
- Nothing is running. Six feature verification, machine-code gates,12+10 smoke,
  108 full fixed-count and180 full concurrent processes completed. The25 bound
  source files in both C4 campaigns equal the implementation freeze.
- Independent C4 arithmetic audit and a separate root-agent grouping/hash audit
  passed18,096 numeric cells and1,560 empty cells. Sources are
  `sources/C4_MEASUREMENT_AUDIT.md`, `results/c4-audit.json`, and
  `results/c4-root-audit.json`. Original data are never replaced by later code.

C4's unique responsibility is current support plus unconsumed owning-edge
exact deaths plus pending; internal cut/destruction batches complete it. It
removes the birthOwner inventory and Owner HashMap, preserves the native API,
and pays real Drop/failedCAS/final cleanup. Two independent reviewers checked
libSHA256`1cd55f7e01bf80210c3779532e9ec804e24ad114be175506eee7d5d9b7aa25c3`.
Its25,361-state model is bounded and uses abstract prevalidated acquisition;
no complete Rust weak-memory or global-originality claim follows.

Hardware is mixed:64-key3R4W Partition362.518k completed writes/s versus
Trace286.418k andEdge261.004k, but1,024-key3R4W48.434k versus50.695k/50.343k.
16,384-key constant-hash oldRoot is554.994ms full lifecycle versusTrace364.103ms.
Retain all ranges/tails and semantic endpoint distinctions in the report.
Shared guest, no verified physical isolation/NUMA/PMU; these are scoped data.

The remaining target is the common root and O(N) metadata path, together with
native physical support during dynamic Q interpretation and durable commit
choice. Any disjoint-writer continuation must explicitly distinguish the
existing whole-View conditional CAS contract from a different local read-set
transaction API. Do not silently weaken atomic snapshots or conditional
failure semantics. Keep generation/ABA, descriptor lifetime and synchronous
recovery decisions as separate proof obligations. Main and frozen parent
branches remain untouched; no merge has been performed or authorized here.

## Next theory checkpoint — explicitly unimplemented

Read [DISJOINT_COMMIT_FRONTIER.md](theory/DISJOINT_COMMIT_FRONTIER.md) and its
[separate independent review](theory/DISJOINT_FRONTIER_REVIEW.md). Final note
SHA256 is`cf160315d0ab8a56aef7fc19ebb09d698ef8dd6e76eaf997c2654d551179e40a`.
This is a new conditional derivation with hand-derived witnesses, not a C5 Rust
implementation, model-checker run or hardware measurement. It does not change
C4's audited report or measured source.

The existing whole-View expected-identity contract allows at most one success
from one captured version, including no-op publications; this outcome theorem
does not mandate a physical global CAS/cache line. A different local-read-set
transaction API may admit disjoint commits, but must cover all reads, negative
queries, predicate/layout dependencies and write preconditions. Preserve both
contracts separately; never report the weaker validation predicate as the same
whole-version success semantics.

Two concrete next failure gates are fixed: unchanged descriptor pointers can
hide a commit-status change and produce a mixed snapshot; retiring a descriptor
from an anchor shard can free metadata still installed elsewhere. A delayed
installer can recreate physical support after cleanup. Per-descriptor status
memoization also fails to establish one common cut across dependent descriptors.
The note gives only conditional resolved-Root interval and fixed-home native
partition lemmas; it leaves safe descriptor admission, all-installation closure,
prepared-birth responsibility and finite slot capacity as real obligations.

Next executable research starts with a minimal two-shard, two-transaction,
full-snapshot-reader/collector SC model that rejects these histories under both
explicit API contracts. Only after its lifetime/decision handoff is independently
reviewed should a non-Clone native Rust1.100.0 prototype and full-path hardware
comparison follow. Preserve actual borrowing, owning return, exact Drop, failed
preparation, helpers, final drain and dynamic interpretation support. No C4
campaign needs to be repeated to start this next experiment, and no new timing
has been manufactured for this theory-only extension.

## Historical checkpoint log

## C0 — restored inputs and frozen questions

- Issue: https://github.com/nazozero/nazo-state/issues/33
- Branch: `research/33-native-lifetime-round5`
- Parent: `f0c662d9da699985c03b158c7d0ae39c21e8d9f7`
- Q fixed input: `1778a60935b851e463d02cc05b3a7b50d20b8fd3` (#34 C9).
- Compiler checked: rustc 1.100.0 (0ef1bc386 2026-11-09), LLVM 23.1.5.
- Parent research directories and main are unchanged. No parent benchmark is
  pending, and no large experiment has started.

The parent native bridge's registry lock already supplied atomicity; Local
Seal on top was redundant. The actual open problem is safe first use, stable
native ownership, exact retained support and concurrent ownership transfer.

## Active hypotheses, not accepted results

- H1: immutable-layout root protection can be safely narrowed to the actual
  native object borrowed; its support and returned API must narrow together.
- H2: a no-resurrection rule for successful conditional updates gives a
  monotonic support cut for old allocations even when layouts grow/reorder.
- H3: one successful root CAS can publish conflicting prepared transitions;
  this removes a registry critical section but not the necessary shared
  linearization point or failed-CAS/reclamation work.
- H4: no bounded generation counter is needed if allocation identities are
  protected across validation and references use the validating load's
  provenance. Pointer-address ABA still requires a proof, not an assertion.

Two unresolved proof obligations must precede unsafe implementation: scanner
must not dereference an unvalidated/stale hazard announcement, and a scan must
not miss ownership transferred between a pinned old root and a new root.

## Next executable steps

Read `theory/LIFETIME_CUTS.md` and `theory/COMPATIBILITY.md` once the independent
derivations are available; settle one minimal correct protocol, preserve
negative controls, then implement the Rust ownership path. Use fixed reader
capabilities initially and charge registration, scans and allocations.

Before costly tests/timing: commit and push source, record exact commands and
budget here, then add an issue comment with the fixed SHA. Keep only compact
source-bound data; no binaries or large traces. Hardware is a shared guest;
affinity/CPU labels cannot certify physical exclusivity or PMU traffic.

## C1 — predecessor ownership cuts and native prototype

The initial candidate now has a scoped SC proof (`theory/LIFETIME_CUTS.md`)
and an independent code review (`theory/INDEPENDENT_REVIEW.md`). The successful
root CAS publishes a private immutable directory and its predecessor link,
transferring the old chain without a later enqueue. The sole collector cuts
the chain below a hazard-protected root and marks its native support plus
known Root and exact Entry certificates. The no-resurrection inheritance
condition lets it ignore unknown later roots without dereferencing stale
announcements. Same-slot Root-to-Entry narrowing changes the API's permission.

Implemented: arbitrary Eq+Hash keys and exact collisions, stable non-Clone
entries, sorted-hash directory, partial updates, multi-key conditional CAS,
dynamic insert/remove, explicit-time lazy TTL, exact normal destruction and
postcommit collector panic safety. No registry lock, per-object Arc, finite
generation counter, or separate retirement enqueue appears in this path.
The directory is still copied on every update; successful writes contend on
one root; reader registration is fixed; collection is single-owner and paid.
Remove does not yet return owned T. No durability or Q certificate engine is
implemented by this prototype. Full and projected guards have distinct rights.

The independent finite model checked 2,244 support histories / 33,660 prefix
comparisons, 12,778 acquisition/collection states, and 134 two-writer/two-cut
ownership states. Mutated controls retain concrete failures. These are bounded
SC checks, not full Rust weak-memory verification. Twelve Rust tests cover
non-Clone sharing, exact drops, pauses, collisions, dynamic layouts, multiple
writers, atomic pairs and user-code panic boundaries.

Before the full campaign, an actual release-binary smoke (nine processes)
and hot-loop disassembly were reviewed. All payload and ownership operations
were retained. One successful point read contains three xchg instructions
(Root announcement, narrowing, clear); whole snapshot has two. A proposed
Release narrowing proof is a NEXT hypothesis, not part of C1's measurements.

Next commands after this source checkpoint is remotely fixed:

    python3 research/native-lifetime/scripts/verify.py
    python3 research/native-lifetime/scripts/run_campaign.py --budget 300

The campaign has 32 conditions, three matched backends, separate throughput
and latency processes, three balanced repetitions, 180ms windows. It includes
1/2/4 genuinely conflicting writers, paired reader/write rates, online
collection and final drain. Maximum subprocess timeout is 30s. Preserve all
admitted observations and reversals. PMU probe in this guest returned ENOENT;
no cache-coherence counter or physically exclusive-host claim is permitted.

## C1 data checkpoint — full-path benefits and serious counter-results

Measured source: `eaf4386f2fa3b5464b5caf9ff39373c3ba1d147b`.
Campaign finished in 129.114s: 576 processes, 1,728 raw rows, 576 summary
rows. All frozen source/binary hashes matched. Independent audit recomputed
24,120 numeric summary cells and all 192 candidate lifecycle balances.
Every candidate run reclaimed one old View and one replaced Entry per
successful update, ended with zero protected retired Views, and retained
exactly N-1 shared current Entries whose birth Views were retired.

The first results are deliberately mixed. With 64-byte payloads and one
writer/no readers, candidate/ArcSwap medians were about 633/381ns at 8 keys,
2,457/1,933ns at 64 keys, and 15,718/30,040ns at 1,024 keys. With 4KiB
payloads, the small-table candidate regressed severely: about 18,734ns/update
at 8 keys and 21,429ns at 64 keys. Native collection/allocation placement and
deferred cleanup are actual complete-path costs, not mathematical necessities
established by the support theorem. In one 8-key/64B case final drain alone
was 55.42ms (median), so measured writer-window throughput is not end-to-end
completion cost. See all data and the independent audit for exact numbers.

Multi-reader workloads often favor the candidate's aggregate rates, but the
achieved write rates differ and some tails reverse. No universal tail or
engine performance claim follows. Next steps: prove/test Release narrowing,
test explicit owned-value return, and isolate collector placement with a
same-protocol writer-inline versus background control. Preserve C1 results;
do not silently replace the negative cases with an improved variant.

## C2 — permission narrowing and delayed native ownership return

C1 byte-exact data plus independent review are fixed at
`fe55efb4384404f890d3439da1e720752330c47c`. The immediately preceding upload
normalized CSV line endings; `results/transfer-audit.json` records that transport
failure and restoration to the original hashes. No numeric measurement changed.

The `release-narrowing` feature keeps initial Root announcements, current-root
loads, root CAS, collector scans and slot ownership synchronization SC. Only
same-slot projection and final clear become Release. Two independent reviewers
checked the C++20 SC coherence floor and last-use happens-before argument.
The relation checker has four failing weak controls and 62 slot-history
shapes / 17,454 candidates; it is not a complete weak-memory model checker.

`remove_owned` now returns a unique Removal ticket after its conditional CAS.
The ticket keeps its Entry alive. `try_recover` first does normal collection,
then scans other slots and known retained Roots before transferring the raw
Owner into owned `(K,V)`. A held Root or Entry blocks return; projecting a
Root onto a different Entry can allow it. Wrong-domain collectors reject the
ticket. `Missing` refers to the consumed snapshot; no implicit current retry
or FnOnce replay is added. Arbitrary native Drop can still panic post-removal.

Seventeen Rust tests pass in both SC and Release-narrowing configurations,
including an independent inherited-Root/orphan-owner test that would reject a
pool-membership-only extraction. Both review documents bind actual source.

The new measurements separately discriminate (a) order lowering, (b) native
retention and 64MiB touched pressure, (c) background versus writer-inline
collection every 64 successful writes, and (d) nominal paced write load.
The placement control changes both scheduling and batching; it is not an
isolated proof about remote allocator free. Timings include final drain and
Domain destruction; the complete interval starts before the main start-barrier
wait, conservatively including any remaining setup wait. Actual write rates
and skipped pacing intervals remain visible.

Before the new bounded follow-up, both actual binaries were inspected: point
reads change 3 xchg to 1, full snapshots 2 to 1, with payload access retained.
SC binary SHA-256: `18afc829b8d0b4bf1cb4fdbd2c4d6e8187be6ecd3b3bf252816504cfd36c47fa`.
Release binary SHA-256: `4eae7a76bacbb4045f732ab195abdb55897b7e8b3d9342b7c1a4607b0ea29050`.
Short smoke: 24 processes / 72 rows passed; not a comparative performance result.

Next commands after this source is pushed (no simultaneous benchmarking):

    python3 research/native-lifetime/scripts/verify_c2.py
    PATH=/home/agent/.cargo/bin:$PATH cargo +1.100.0 build --release --offline --manifest-path research/native-lifetime/prototype/Cargo.toml --features release-narrowing --bin lifecycle
    python3 research/native-lifetime/scripts/run_lifecycle.py
    python3 research/native-lifetime/scripts/run_followup.py --budget 300

Follow-up: 24 build/workload/placement combinations, three rounds, separate
throughput and latency passes, 1s windows: 144 processes. Native ownership
counts, final drains and process CPU are reported alongside throughput. Keep
C1 evidence unchanged. No main merge or general engine victory is authorized.

## C2 data — measurements finished, next cost question isolated

Measured source: `3735ee5edc9f3f38eb509809f3f60a2baf134159`.
All 144 follow-up processes completed in 150.107s, producing 432 raw rows
and 144 summary rows. The runtime source/binary checks passed. Independent
numeric audit is being prepared; raw evidence is saved before the next code
change. No benchmark is currently running.

Read-only point throughput medians rise from 27.499 to 34.831 million/s at
8 keys and 25.206 to 28.849 million/s at 64 keys with Release narrowing.
These are actual native query paths, not isolated atomic timings. The 64-key
whole-snapshot change is much smaller (6.986 to 7.107 million/s).

The collection-placement experiment rules out treating the earlier severe
small-table cost as an established mathematical lower bound. At 64 keys /
4KiB payload / one writer, completed writes divided by the full lifecycle
interval are 60,919/s for background collection and 975,139/s for inline64;
matched ArcSwap is 623,363/s. At 8 keys, inline64 is still below ArcSwap
(1.755 vs 2.464 million/s). Both batching and execution location change,
so this does not isolate allocator remote-free cost. The nominal 100k/s
pacing actually achieves about 86–88k/s for SC/Release/ArcSwap and 71k/s
for RwLock; this is not an exactly matched actual-load tail comparison.

Four separate lifetime/pressure processes each created and eventually
destroyed 2,112 non-Clone objects. With 64 current objects, four paused point
guards retain 68 live objects; one full old snapshot retains 128. The matched
ArcSwap controls have the same bounds. Logical destruction and allocator RSS
release are distinct; all touched 64MiB pressure and stages are preserved.

The next mathematical discriminator is `theory/EDGE_SUPPORT.md`: record the
exact support removed by each successful publication edge, consume that
evidence once with the predecessor cut, and use it to avoid whole-current
support marking and whole-live-owner scans. This is theory/finite-model only
at this checkpoint. It adds death descriptors, a collector owner index and
pending-death bookkeeping. Address reuse, delayed owner arrival and the
mass-death/long-held-Root reverse regime must remain explicit. Independent
review precedes a Rust variant; any new timing needs another source freeze.

C2 audit is now complete. The measurement author's separate checker reproduced
all 144 emitted stdout hashes, 10,344 numeric and 1,320 empty summary cells,
17 frozen-source hashes and all lifecycle/conservation gates. A second root-
agent recomputation independently checked the same summary arithmetic and
byte-exact committed data at `eea7fc4439e1c8c9e1cf2f7f560f2d6174456bb4`.
See `sources/C2_MEASUREMENT_AUDIT.md` and both follow-up audit receipts.
No previously recorded timing or CSV byte has been changed.

## C3 — exact edge support replaces repeated live-support scans

C2 full data is fixed at `eea7fc4439e1c8c9e1cf2f7f560f2d6174456bb4`, with
completed arithmetic/cost review at `df8b5ee030ffd47a7873c2590d32d8a0f0c6bda3`.
The new `edge-support` feature stores exact removed allocation descriptors on
the successful publication edge. One-shot cuts deliver these into persistent
pending deaths. Unprotected birth Views release raw Owners into a collector
address index. Only pending deaths are tested against Entry certificates and
known historical Roots, using immutable cached hash plus exact identity.
Current support and the whole indexed live-owner pool are not scanned.

Two independent reviewers accepted the scoped code/proof composition at
lib.rs SHA-256 `7435062d7a81a78229844fdbdeca1b062db295d5153b904fd8835e43003a372d`.
The six new independent tests cover staging/failed CAS, delayed birth ownership,
old cut boundaries, ownership-return death cleanup, exact hash collisions and
postcommit native-destructor panic. Existing17 tests pass in each trace build;
all23 pass in each edge build (SC and Release narrowing). Fmt and strict
all-target/all-feature Clippy pass. `results/verification-c3.json` records all
four configurations. The expanded set model still checks73,568 cases and
220,704 passes with zero positive violations and explicit reuse negatives.

The source adds real costs: removed Vec metadata/allocation, Owner hash index,
pending evidence and repeated old-Root membership. These are not yet a speed
result. The fixed-count harness charges actual non-Clone4KiB allocations,
reads, complete metadata rebuilding, old Root/Entry retention, collection and
all final destruction. Common per-identity diagnostic counters are timed and
disclosed. Actual receiver/payload black boxes and a release disassembly check
guard against the parent's eliminated-local-atomic failure. A separate six-
condition concurrent matrix includes3R/4W conflicts and matched Arc controls.

Before costly timings, freeze and push the complete source/contract. After the
short smoke and assembly gates, run consecutively:

    python3 research/native-lifetime/scripts/run_edge.py --budget 120
    python3 research/native-lifetime/scripts/run_followup.py --edge-matrix --release-binary research/native-lifetime/prototype/target/release/bench-trace-c3 --edge-binary research/native-lifetime/prototype/target/release/bench-edge-c3 --out research/native-lifetime/results/edge-concurrent --milliseconds 500 --budget 240

The fixed-count campaign is72 processes; the concurrent campaign144 processes.
Both reject an existing output receipt. Retain every failed or reversed case,
compare complete-lifecycle rates instead of silently crediting deferred work,
and bind actual source/binary bytes to the receipt. Do not modify prototype,
scripts or EXPERIMENTS while either campaign runs. Separate C4 theory may
explore whether ownership partition itself can remove the new Owner index;
it is not part of C3's implementation or timing claim.

C3 pre-timing gates finished: eight fixed-count and eight concurrent smoke
processes passed (smoke rates are not comparative evidence). The actual four
release executables retain acquisition/confirmation, publication CAS, cut and
native byte loads; see `results/c3-assembly-audit.json`. Binaries are not stored
in Git. The fixed-count trace/edge SHA-256 identities are
`66b0fab3de0a88195c361a9b279380a387c8f2e1995f84ac6426abcb2f7fe469` and
`aeff1ab4cbb7b15818c860a114c34139d42bbea074f06857c1570352595f3ef7`.
Concurrent trace/edge are
`a4c0e696e7d0c7d9df57621c0353199481568fbe2c6b88dacfa8b6d6d5055bfb` and
`de5d3b079c996e69e1a5328b74c81ae3dfc2592e76317a796dd14adf7e15bf5b`.

The C3 fixed-count campaign from `952fc56362fba0abbf2261f271c47c6ad1fcaac6`
has now completed:72 processes /72 raw rows /24 summaries in17.195s. All source,
binary, exact-current/old identity, cross-variant checksum and per-allocation
destruction gates passed. Its raw evidence is in `results/edge/` and is saved
before the longer concurrent campaign. No current-source change has been made.
An independent result audit is still pending; retain both current/post-setup
and complete-lifecycle endpoints and the reverse cases before drawing conclusions.
Next run the already frozen concurrent command above into `edge-concurrent`.

The C3 concurrent campaign also completed:144 processes /432 raw rows /144
summaries in78.401s. Run HEAD was `666b5077a90808df71d96b3d487ede3555fbac27`;
all executable sources are byte-identical to the C3 source freeze above.
Runtime source/binary and final-state gates passed. Raw data is preserved in
`results/edge-concurrent/` before any C4 implementation changes. Nothing is
running. Independent audit is finishing. Preserve the decisive reversals:
constant-hash16,384-key old-Root membership is slower, and edge-support does
not uniformly improve genuine4-writer contention or final drain. Eliminated
marking is not synonymous with eliminated collection cost.

C4 is a separate theory under review: can unique ownership be partitioned
between current membership, unconsumed death edges, pending deaths and a
temporary destruction batch, without persistent birth ownership/index? Its
finite model must include a successful publisher paused while later commits
and collection reclaim its own proposed View/native object. Any successful
post-CAS cleanup may then touch only local Vec metadata, never that proposal
or its possibly freed entries. No C4 Rust or timing claim exists at this data
checkpoint. Read `OWNERSHIP_PARTITION.md` when completed; do not reinterpret
C3 measurements as evidence for that different ownership representation.

C3 independent arithmetic/metadata audit is complete:216 process stdout hashes,
3,384 fixed-count summary values,10,416 concurrent values and1,248 empty cells
match; all72 fixed traces also match independently derived identity/checksum,
native retention and support/death/index count formulae. A separate root-agent
CSV recomputation confirms all summary cells and byte-exact committed hashes.
See `sources/C3_MEASUREMENT_AUDIT.md`, `results/c3-audit.json` and
`results/c3-root-audit.json`. No C3 raw observation has been replaced.

## C4 — unique native ownership is the publication partition

C3 audited evidence is fixed at `2f45a3f22003fd6fa243f56f8f9c26b051a80bfc`.
The new `edge-ownership` feature implies `edge-support`. It removes published
View.births and Garbage.objects entirely: current support owns its members,
unconsumed owning predecessor edges own exact deaths, and pending owns consumed
deaths. Internal cut bundles and temporary RAII destruction batches complete
the multiset partition. Historical directories are borrowing metadata only.
Private staging remains a raw-Owner Vec. CAS success has no required later
native registration or owner transfer; its cleanup touches only local metadata.

Two independent theory/code reviewers accepted actual lib SHA-256
`1cd55f7e01bf80210c3779532e9ec804e24ad114be175506eee7d5d9b7aa25c3`.
The finite two-writer model checks25,361 states/89,493 transitions/189 terminal
enumerations. It explicitly finds a publisher paused after success while its
proposed View/new Entry are reclaimed. This forbids touching either on resume;
the chosen pre-CAS ManuallyDrop plus local set_len(0) handles that boundary.
Private preparation panic, failedCAS, one-shot D, native Drop unwind and owned
return have separate positive/negative checks. No weak-memory/provenance model
completeness or global originality claim is made.

Rust verification has passed all six configurations:17 tests in each trace
ordering,23 in each indexed-edge ordering,27 in each direct-partition ordering.
Fmt and all-target/all-feature strict Clippy pass (`verification-c4.json`).
New independent tests cover mixed ownership buckets during DomainDrop, one
native destructor panic across those buckets, failed-proposal private Drop
panic, and recovered native values that outlive Domain. Only inventory-count
expectations change between representations; original native semantics stay.

This source checkpoint precedes release rebuilding and timing. Rebuild trace,
indexed-edge and partition binaries under new `*-c4` filenames; retain earlier
binary files so historical source/binary audits still work. Inspect actual
optimized synchronization/native loads and run separate short smoke first.
Then publish the gate receipts before costly campaigns. Commands after those
gates, run sequentially into fresh outputs:

    python3 research/native-lifetime/scripts/run_edge.py --trace-binary research/native-lifetime/prototype/target/release/edge-trace-c4 --edge-binary research/native-lifetime/prototype/target/release/edge-support-c4 --partition-binary research/native-lifetime/prototype/target/release/edge-partition-c4 --budget 120
    python3 research/native-lifetime/scripts/run_followup.py --edge-matrix --release-binary research/native-lifetime/prototype/target/release/bench-trace-c4 --edge-binary research/native-lifetime/prototype/target/release/bench-edge-c4 --partition-binary research/native-lifetime/prototype/target/release/bench-partition-c4 --out research/native-lifetime/results/partition-concurrent --milliseconds 500 --budget 240

Expected matrices:108 fixed-count processes and180 concurrent processes.
No C4 hardware improvement is claimed at the source freeze. Report candidate
versus both tracing and indexed-edge controls, complete cleanup/CPU, and old
Root/hash-collision/writer-conflict reversals. C4 inventory zeros do not mean
zero native live support. The Chinese report is being completed as the new
data arrive; its final delivery must include C3/C4 complete-path results.

C4 source freeze: `d48efac4d9cd8680fefe8e925ee2285ef158db4e`.
All six freshly rebuilt release artifacts passed actual synchronization/native
load disassembly gates (`results/c4-assembly-audit.json`). Twelve fixed-count
and ten concurrent smoke processes passed under distinct C4 binary names.
Smoke timings are not comparative results. The indexed C3 binaries remain
unchanged for historical audit. Next execute the two source-bound full campaigns
above without changing prototype/scripts/EXPERIMENTS. Their receipts will bind
the six exact binary hashes and all source bytes, including the3-way inventory
counter distinction. Independent final report review has also tightened the
prefix premise to identities already successfully published by the cut root,
not every allocation whose physical allocation happened before the cut.

C4 fixed-count campaign completed from gate checkpoint
`788f2c587357c3a50db4fd7ca2322d5f4e1a2538`:108 processes /108 raw rows /36
summaries. All run-level source, binary, native identity/checksum and exact
final destruction gates passed. The source bytes remain identical to the C4
implementation freeze. Raw data are in `results/partition/`, saved before the
longer concurrent campaign. Independent arithmetic audit and comparative
interpretation remain pending; do not label an inventory counter zero as no
live native support. Next run the frozen180-process concurrent command above.

C4 concurrent campaign also completed:180 processes /540 raw role rows /180
summaries in99.117s, run HEAD `60ead124fec55976731a45b2a0e3c65244dca29c`.
All frozen source/binary checks and final state gates passed; executable source
bytes still equal the C4 implementation freeze. No benchmark is running.
Evidence is in `results/partition-concurrent/`; preserve these raw observations
before installing the independent C4 auditor. Both campaigns now await separate
arithmetic review and a root-agent independent summary/hash recomputation.
Preliminary fixed-count results already preserve counterexamples: removing the
owner index does not remove long old-Root collision membership costs. Compare
C4 variants inside this new campaign; do not attribute cross-campaign host
variation in the trace control to an algorithmic improvement.
