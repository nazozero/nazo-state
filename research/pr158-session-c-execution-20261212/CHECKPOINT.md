# Session C — PR #158 checkpoint

## Identities / responsibility

- Main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
- Latest observed PR: `3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a`,
  parent c776ac89, tree `240513d39ad668c7f80ec7def70b89b473224e58`
  (observed 2026-12-12 08:35 UTC). This adds pause-frame-boundary tests,
  test-only hooks and evidence; C has not inspected its pending CI.
  Production H pair remains c776. Previous c776 PR CI `48937466697`, push `48937459776` and Redis compare
  `48937466629` completed success (verified 2026-12-12 06:58 UTC).
  A reports 19/19 PR, 16/2 conditional skip push, and 81 successful Redis steps.
  Earlier f1 PR CI48927790582 19/19, push48927785041 16/2 skip and
  Redis48927790553 passed; these are correctness, not performance gates.
- First three C leaves share frozen parent: `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`.
- A integrates; C does not merge or open another PR. No local performance load.
  Shared heavy lock `/workspace/scratch/nazo-state-pr158-heavy.lock`, inode
  `265119`, must not be replaced. A's default-build SIGKILL already excludes
  repeating that local path or relabelling CGU128 as default (7639589370).

## Independent products

| Product | SHA | Decision |
|---|---|---|
| Plain dispatch skips duplicate outer effects collector | `d7553f347a775dc0c4da8552094f81f189e6fc17` | **HOLD** |
| Private Counter repr(C), unchanged 288 bytes/atomics | `dd01a199969b252b028e69e1d91aa69b3b14075d` | **HOLD** |
| Direct one-use MGET callback | `5b8d62b06a495fdf238ff95356f24bc67c4725d8` | **REJECT for current adoption** |
| Lazy command identity, parent bbf4bf8b | `b8bdd512edd46dd6fd6342f85dfc10fbbec6bd25` | **REJECT** |
| Dispatch receipt, parent f1b59373 | `4b839b235e405fb5a43236d471cbef7ad00c953b` | **HOLD: S3 Embedded GET and memory counterexamples; no x86 expansion** |

No other C leaves are combined; Args/runtime/owner semantics are unchanged.

## Completed effects / Counter acceptance

Controller `8f1d5b4b1f85aedf23ddc5591bc9a94ea3881b36`,
[run 48911012971](https://github.com/nazozero/nazo-state/actions/runs/48911012971).
Both architectures built all three real full-default O3/ThinLTO/debug1/CGU1
ELFs; each passed the same 8/8 Memory/Write/Sync, protocol, replication,
transaction, recovery and real WAL EIO oracle. Detailed frozen gates remain
in plan.json; correctness success is not performance adoption.

- ARM job `150426075613`: 288 windows; 12/12 shared AA cases eligible.
  Three physical server CPUs and one separate physical client CPU.
- x86 job `150426075160`: 288 windows; 11/12 shared AA cases eligible.
  R2 TCP4/P16 GET AA throughput B/A=`0.9335730351`, outside [0.95,1.05].
  Exit 2 means completed diagnostic AA, not build/semantic failure.
  Three server logical CPUs / two physical cores, with explicit client SMT sharing.
- Both architectures: eight TCP4 small-request cases trigger >=90% client CPU.
  Their throughput cannot establish either benefit or absence of benefit.
  CPU includes server and clients; P99 is whole-batch, never divided by pipeline.

Retained paired-median decision evidence:

- **Effects ARM:** TCP1/P1 SET T -1.568%, total CPU +1.664% (4/4 worse),
  batch P99 +1.725%. R3 TCP4/P16 SET batch P99 +11.870% (4/4 worse).
  Several client-limited cells have approximately 0.7–1.9% lower total CPU.
- **Effects x86:** R3 TCP4/P16 SET total CPU +0.574%, batch P99 +3.849%
  (tail 4/4 worse). Limited throughput and failed GET AA are retained.
- **Counter ARM:** TCP1/P1 GET T -1.649%, total CPU +1.519%, P99 +1.655%
  (each 3/4 worse); R2 MGET64 T -1.095%, CPU +1.032% (3/4 worse).
- **Counter x86:** R3 MGET64 T +1.321%, CPU -1.246%, P99 -1.405%
  (each 4/4 better); some limited mixed/MGET cells reduce CPU 1.5–1.8%.
  These do not establish general Pareto gains or cancel ARM negatives.
- Live PSS variation is not an allocation-size reduction. No automatic
  adoption, pooling, trimming, retries or AA subtraction.

Original evidence, no raw recomputation/repackaging/re-upload:

- ARM artifact `16590154231`, SHA256
  `2bae4ed81210715771263a86431ecc8f0ba26d4dfba6e156110ec51ae34e2e5c`.
- x86 artifact `16592380893`, SHA256
  `848c623098c59b76f54aac8532bbac238e8b4e6f1a7beb81c0ac961f42f81f96`.
- Only five new identity/oracle/summary files per architecture were read once
  by direct tool transfer; no ELF/source archives passed through model context.
- ARM decision [7641926476](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7641926476).
- Ordinary CI `48911012994`: 16 success, 2 configured skipped, no failure.
- First controller run `48907372951`: Cargo succeeded, reader failed, zero
  oracle/windows. Artifact `16587346572`, SHA256
  `5c539ceb2e1db53b7e2897b1f845d2021bcfbbd6a016cf484e831daf0cbcd401`.
  The repaired reader has 2 positive/15 rejection controls; fault is not product evidence.

## Completed MGET acceptance

Frozen study `f12aa59d96177a8290d3fff0401c5c27316beba2`,
[run 48915725586](https://github.com/nazozero/nazo-state/actions/runs/48915725586),
job `150442090799` succeeded: default x86 parent/MGET only, 12/12 AA eligible,
192 completed windows, unchanged oracle 8/8 for each arm. Product blob equals
5b8d62b. Four MGET cases increase total CPU and whole-batch P99:

- R2 MGET4: CPU +0.879%, P99 +7.263% (both 4/4 worse).
- R3 MGET4: CPU +0.941% (4/4 worse), P99 +5.569% (3/4 worse).
- R2 MGET64: T -1.343%, CPU +1.950%, P99 +2.738% (each 3/4 worse).
- R3 MGET64: T -0.432%, CPU +0.363%, P99 +0.992% (each 3/4 worse).
- Mixed50 P99 +26.355% (4/4 worse). Eight small TCP4 cases remain client
  CPU limited; the two MGET64 cases are not. Explicit x86 SMT sharing remains.

Complete debug1 ELF grows 355,530,984 -> 362,514,248 bytes (+6,983,264;
6.66 MiB), not a .text-size claim. The fresh wrapper records child / waited-descendant max-RSS as
11,185,240 / 11,491,996 KiB, not aggregate concurrent process-tree RSS.
Parent dependency build versus candidate reuse prevents isolated build-cost
ratio claims. No new local default build is justified by these peaks.

Artifact `16593011767`, SHA256
`f50d49149f5b7d8335eaee89f9e37a9231798eb2c8d9e008ee0358a570b27a78`.
Only four new identity/oracle/summary files were read once by direct transfer.
Decision [7642489666](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7642489666).
Ordinary CI `48915725613`: 16 success, 2 configured skipped, no failure.
No C build or performance job remains in flight.

## Completed lazy identity acceptance

Product `b8bdd512edd46dd6fd6342f85dfc10fbbec6bd25`, parent bbf4bf8b;
frozen study `77b9fa90cd2e30846e99749d95cfd9b4f29641b0`;
[run 48926675380](https://github.com/nazozero/nazo-state/actions/runs/48926675380).
Two default O3/ThinLTO/debug1/CGU1 builds succeeded, each 8/8 oracle;
192 windows completed, two physical server + two separate client cores,
no client-capacity warnings. Workflow failure is a diagnostic-gate exit:
11/12 AA; R2 TCP4 P16 GET throughput AA 0.946475632 < 0.95. Its AB
+8.8607% throughput is diagnostic only. No repeat of this failed cell.

- Valid four MGET cells: throughput +1.4502% to +2.3044%; retain these gains.
- P1 GET throughput -2.8546%, total CPU +4.1616%, whole-batch P99 +3.8434%,
  all 4/4 adverse. R2 TCP4 P16 SET -1.4309% / +1.8414% / +12.0232%,
  all three directions 3/4 adverse.
- Service PSS +2.4465% to +3.4588%; all 44/44 AA-valid AB pairs increase
  service/total RSS/PSS. Exact KiB cannot be inferred from ELF sections.
- ELF .text +35,056 B; .rodata +4,352 B; .data.rel.ro +12,256 B.
  Complete debug1 ELF +115,768 B, not the .text increment.
- P99 is whole-batch including reply checks, not per-command. The old small
  summary lacks per-case 10,000-client-sample proof; do not invent that gate.
- True grouped Write/Sync adds one discarded first-root lookup per actual
  group in this leaf (N becomes N+1). This is a source cost, not a new timing.

Artifact `16598375626`, SHA256
`78182733e8131b25110e544c68bd365a27e6d8b02a81cc8a4d52befc329197dd`.
Only identity, summary and two oracle summaries were read once; no raw replay
or ELF download. Ordinary CI `48926675437` 16 success / 2 skip.
Initial 52a61497/f3b10e49 failed E0308 in emit (CI48925686425); corrected
b8 retained that failure, and initial study48925686517 was cancelled.
**REJECT current adoption; do not expand embedded/grouped performance gates.**
Evidence/decision: PR comments 7643964871, 7644506077.

## Completed dispatch receipt primary study

P5 `4b839b235e405fb5a43236d471cbef7ad00c953b`, direct parent
`f1b59373a5bdf80f66356704ddfb9b82a5a06b51`, product tree
`6c65a49279453438d5c1fc41e1e89b5fd884fe25`.
Frozen S1 `99fb708241bee56d335e764388159dd0a5c48365`, tree
`2813dedba48ae67c12cdb41acf4b8c6368b65878`, branch
`research/pr158-session-c-dispatch-receipt-20261212` remains immutable.

[Run 48937970992](https://github.com/nazozero/nazo-state/actions/runs/48937970992),
job `150515790581`: two actual aarch64 Rust1.100/default-feature
O3/ThinLTO/CGU1/debug1 ELF builds, each ordinary oracle 8/8; 192/192
windows, ordinals 0..191 without gaps or duplicates. Memory/Write/Sync
RESP2/3 plus real Write/Sync EIO, recovery and assertions passed. Request
counts can differ by one; this is not byte-identical transcript evidence.
Ordinary P5 CI48936299553 and S1 CI48937970930 both 16 success / 2 skip.

- Two physical service cores [0,1] / two separate client cores [2,3], no SMT
  sharing, unlimited CPU quota, maxclients16. Do not infer exact TIDs,
  reactor balance or simultaneous saturation from the small summaries.
- All 24 stage/cases passed quality, geometry and >=10000 batches per client;
  no client-capacity warning. Twelve cases, four AB/BA/BA/AB pairs per stage.
- AA **11/12**. Only R2 TCP4/P16 GET invalid: throughput ratio
  `0.9027557934673003`, whole-batch P99 ratio `1.6961041623700504`.
  Retain its AB as diagnostic; no benefit claim or retry.
- Workflow failure is completed diagnostic-gate exit, not build/oracle failure.

AB paired medians, percent (P5 / f1); CPU includes service plus all clients,
P99 is pooled whole-batch latency including reply validation, never per-command:

| Case | Throughput | Total CPU/op | Batch P99 | Service PSS |
|---|---:|---:|---:|---:|
| R2 TCP4/P16 GET, invalid AA | +4.154 | -0.791 | -0.007 | -4.701 |
| R2 SET | +3.329 | -1.927 | -2.751 | -4.789 |
| R2 mixed20 | +5.409 | -3.321 | -2.703 | -4.652 |
| R2 mixed50 | +2.289 | -2.029 | -3.328 | -4.676 |
| R2 MGET4 | +0.106 | -0.301 | -0.242 | -4.528 |
| R2 MGET64 | +1.485 | -0.723 | -1.602 | -4.777 |
| R2 TCP1/P1 GET | +0.333 | -0.607 | -0.618 | -3.947 |
| R2 TCP1/P1 SET | -0.241 | +0.492 | -1.492 | -3.972 |
| R3 TCP4/P16 GET | +6.213 | -3.467 | -4.790 | -1.566 |
| R3 SET | +4.409 | -2.686 | -3.615 | -1.500 |
| R3 MGET4 | +0.974 | -0.484 | -2.158 | -1.492 |
| R3 MGET64 | +2.302 | -2.321 | -2.937 | -1.381 |

R2 SET, mixed20 and R3 MGET64 improve T/CPU/P99 in 4/4 pairs. R3 GET
T/CPU improve 3/4, P99 4/4. Several tiny mixed50/MGET/P1 changes lie
within same-ELF AA drift; no general improvement or AA subtraction claim.
No valid case has T, CPU or P99 strictly adverse in all four pairs. This
is not equivalence or absence of adverse medians (retain P1 SET).

All **44/44 eligible AB pairs** reduce service and total PSS/RSS. Case
median service PSS -4.789%..-1.381%, service RSS -4.069%..-1.246%,
total PSS -3.476%..-0.809%, total RSS -2.721%..-0.483%. AA service-PSS
median drift <=0.389% absolute. The four summaries lack absolute KiB deltas.
Full ELF 355549616 -> 355718480 bytes (+168864); .text +59024,
.rodata +128, .data.rel.ro +48, .data unchanged, .bss 376 NOBITS unchanged.
Do not conflate ELF bytes and residency or assign an unmeasured cause.
Parent ELF SHA256 `8f3517dd98ec611c1e9e7f3e655d242b1cc6a59a53265df72f428479e0d1c8c8`;
P5 `ca2d2591749a3a778cd04f5c673d6d79036207f522096883807aae729d71e906`.
Build child/waited-descendant max RSS 11563820 / 11742492 KiB is not
aggregate process-tree peak; dependency reuse precludes build-speed claims.

Artifact **16603066613**, SHA256
`347dbcdf60887741bd82e4cc54899cd4952a7e0b97be52f1061d8897e30f646d`.
Only identity, summary and two oracle summaries downloaded once; no raw,
ELF or logs. Local `new-results-48937970992-receipt/` holds those four.
Result/correction comment [7646653927](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7646653927).
**Advance a bounded boundary study, not adoption or overall PR acceptance.**

## Completed receipt boundary study S3

Frozen `be30233ce3c15eaba5f781ef75b221a08d4a3e48`, tree
`85cd05bce36dde70e76333af970c0a14c5348ba1`, unchanged P5 product.
[default run48948986221](https://github.com/nazozero/nazo-state/actions/runs/48948986221),
job150551445119, attempt1: **144/144 complete**, 0 unrun,
`completed_diagnostic_gates`, error=null. Ordinary48948986202 passed16/2skip.
Both default service ELF builds and both exact-rlib Embedded drivers succeeded;
both services passed the same8/8 oracle, including Write/Sync reopen and EIO.
Actual native ARM Rust1.100 O3/CGU1/debug1, libs linker-plugin-lto and bin ThinLTO;
first-party fresh=false, default feature closures unchanged. Each Embedded
uses its arm's exact two rlibs and all122 actual final-bin ordered -L paths,
original driver SHA e2d42b83856e6f37f72d14ef033d10d10e4a98c1cece45b1d966e5ae7eadcb75.
No mixed-arm input or FixedClock instantiation in Memory.

AA numerical ratios pass9/9; actual review qualification passes8/9 because
Write-group reactor geometry / independent witness is unqualified. Retain it
as diagnostic, no positive claim or gate relaxation. All minimum samples pass;
Sync-group reaches10000 batches/client, and no TCP case is client-capacity
limited. Embedded reactor/client-capacity fields correctly remain N/A.
Four paired medians below are percent P5/f1. TCP totalCPU/PSS include clients;
Embedded covers the entire same-process driver+service, never raw Engine.
P99 is whole-batch completion including validation, not per-command.

| Case | T % | totalCPU/op % | batchP99 % | totalPSS % | T/CPU/P99 improvement pairs |
|---|---:|---:|---:|---:|---|
| TCP hash50 | +0.170 | -0.233 | -0.265 | -2.357 | 2/2/2 |
| TCP PING | -0.489 | +0.297 | +0.470 | -3.116 | 1/0/1 |
| TCP GET miss | +0.713 | -0.215 | -0.570 | -2.425 | 3/2/4 |
| Embedded commands GET | -0.809 | +0.824 | +1.043 | +1.881 | 0/0/1 |
| Embedded commands hash50 | +3.411 | -3.301 | -2.912 | +1.378 | 4/4/4 |
| Embedded request GET | -0.814 | +0.821 | +0.627 | +1.569 | 0/0/0 |
| Embedded request hash50 | +3.379 | -3.268 | -3.061 | +2.795 | 4/4/4 |
| Write group (unqualified) | +0.453 | -0.394 | -0.641 | +0.482 | 3/3/3 |
| Sync group | +0.459 | +0.225 | -0.138 | +0.530 | 4/2/3 |

Embedded GET T/CPU are4/4 adverse through both entrances; request GET P99 also
4/4 adverse. Embedded PSS increases3/4,3/4,4/4,4/4 respectively. Sync service
PSS+0.703%, totalPSS+0.530%, RSS likewise, all4 pairs adverse. TCP PING totalCPU
is4/4 adverse though small. Keep AA drift; no subtraction or strong causal
claim from small deltas. The preregistered stopping rule (4 adverse pairs with
T<.95 or CPU>1.05 or P99>1.15 after112 windows) did not trigger; that only permits
completing32 persistence windows and **does not establish no regression**.
P5 cannot be adopted from S1 positives alone. Stop its x86 expansion and do one
bounded structural review before deciding whether a new mechanism is justified.

Group preflight, both arms:64 real commands/32 changing SETs, WAL28712B,
SIGKILL/same-ELF reopen with four clients verifies phases[5,5,5,5]. Write events
`vvvv`:0write/4writev/0fdatasync, count_gate=true but reactor presence=false
(stable and affinity=true). Sync `vsvsvsvs`:0/4/4, presence/stable/affinity=true,
qualified. Scope is **preflight_only**, no claim of witnessing each timed batch.

Parent/receipt ELF SHA256:
- ea6a6d4581b7bfdd7c49490e164f450217d1c53ede38873ecaa224f2f80c5994
- e2f6ff7585bc39d725699d6580ed3a8fededf0ea21c1814ed53889aae46f7bec
Full ELF355550064 ->355718928B (+168864); .text24116608 ->24175632B (+59024),
.rodata+128, .data.rel.ro+48, .data/.bss unchanged. Embedded ELF254946208
->255125416B, SHA55886b867d72e4e5f5a804fa8a008ea42b75275afcaa3e018b72d9f38cab63aa
/2b2cb5ba8cf77bc0e49461141f947dd0afdf8043675eca39828c7d5004498d9a.
Build wall648.780/594.252s, child/waited-desc maxRSS11612256/11798676KiB;
dependency reuse prevents compile-speed comparison. File bytes, .text and runtime
PSS are distinct evidence, no single-cause attribution.

Artifact16606658944 (2154171B), SHA256
`3bc3071cfc911f01b18200d2158e0cc29a2d2f1f19af5e4d2d8093eb7fa89bd7`.
Only four JSON files retained under local new-results-48948986221-boundaries/.
Initial summary selector matched nested summaries and failed after identity;
three missing entries were extracted via the same cached tool file reference,
without another GitHub download API, raw/ELF read, repack or upload. Do not repeat.
Summary SHA e636877f7f820b3632ed905070075d980351683d4ee092fecdfa849ea326df1a.
Identity SHA ef81f05fbd77c0486ce2c4bc6efe6c156044ee25b51033910f276d6af732f1eb.
Results / stop-x86 coordination: comment7648368747.

## Inherited / rejected directions

- TCP26 consuming-Vec remains HOLD; no repeat. Run `48825438472`, final
  [7628833839](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7628833839),
  artifact `16547533122`, SHA256
  `cda1e70792d842aae974f2be0dd75c27ca291ea70c5ad46f35a5d527f9dd1d30`.
  It used O3/LTO-off/CGU128, not default. Other old C negatives and original
  evidence locations remain in checkpoint at 8f1d5b; they are not rerun.
- Args `8d419fc8`/`756b20a6` already adopted into e08. A R3, Probe owner
  `f0e607e9`, Stats `cff134ef`, tracking `451ca27d`, accounting `4d754d26`,
  Zero R4/permanent put `2292ed18 -> d4eaa0bf` stay their existing studies.
  Probe run failures were incomplete AA/tail, not compiler failures.
- A tick public pair: `8adf6251dcd740bae6691fce80611548a2cf115e ->
  36d060c702686233685aa0a2077259e73378d810` changes client Registry fetch_max,
  not access::seconds. Local d62fbdf3 -> bd5aeaca has the same client.rs blob
  `ed55ab6b9f0d64f26b6575abad5fec9b76701ef8`; local commit identity is not public.
  H clock counts/limits at comment `7641942064` are inherited.
- D `c75287c8` covers lazy reactor Lua completion polling, not client tracking
  Weak::upgrade. H lookup/combination negatives `7641839857` are inherited.
- Source exclusions: eight receive/send/interest helpers are byte-identical;
  ordinary Memory turn/flush budgets show no logical batch split;
  successful GET/SET/MGET compact metadata once, full catalog zero; borrowed
  replies unchanged. Old main cannot accept 64-key MGET (ARGS=64 includes verb).
- Static rejections: turn-end stats break cross-client causal observation;
  load/store addition loses stripe/reset updates; deriving calls from histogram
  fails concurrent RESETSTAT (old calls=0,histogram=1 can persist after both
  finish). These are source/abstract-state conclusions, not service experiments.

## Next / active boundaries (2026-12-12 08:40 UTC)

1. Severe main-to-PR ordinary TCP regression remains unresolved. No C leaf
   is adopted. P5 single-original-match receipt preserves each guard, cfg,
   operand, binding and body; six semantic controls unchanged. No ordinal
   second match or fixed 96-entry table. None-path machine-code cost is unproven.
2. Preserve prior receipt source gates: P1 290e0de1/CI48933587095 unused
   macro import; P2 85f7bb9f/CI48933918359 guard-only unused rebind;
   P3 f34ed9bf/CI48934357095 test non_minimal_cfg; P4 8f15fa25/
   CI48934783794 16/2 passed. One first-failure log each already read.
   P4 had no performance study. Exact history remains in frozen S1 checkpoint.
3. New independent workdir `nazo-state-c-receipt-boundaries`, branch
   `research/pr158-session-c-receipt-boundaries-20261212`, frozen S2
   `9ed7e67502ad52c0dfc21b70b1911c4b710a6702`, tree
   `6a5be1fcdcab6893613e05430831794aa6767d66`; native identity verified.
   S2 ordinary48945863894 completed16 success/2 skip. Default48945864069
   failed before Embedded linking: parent default built successfully,
   0 oracle/0 windows. Actual rlibs and 122 ordered dependency paths were
   release/build/<crate>/<hash>/out; helper wrongly assumed release/deps.
   This is a harness failure, not P5 regression. Artifact16605487417 SHA256
   `ed1b1419db0bda217d70819cd68693a1b1ef518937dd8881cda501d4dacadf36`;
   necessary small identity read once, no re-download/ELF/raw. Parent ELF
   `ea6a6d4581b7bfdd7c49490e164f450217d1c53ede38873ecaa224f2f80c5994`,
   355550064B, build991.907s, child/descendant maxRSS11574584KiB.
   Repair S3 `be30233ce3c15eaba5f781ef75b221a08d4a3e48`, tree
   `85cd05bce36dde70e76333af970c0a14c5348ba1`, same C branch frozen.
   Default48948986221 completed144 diagnostic windows as above; ordinary
   48948986202 passed16/2skip. Only four research
   files+manifest changed: exact final-bin -L/extern reader, builder v2
   early error receipt, pins/checkpoint. Real identity122-path check and
   2 positive/10 rejection reader controls precede the next build. No
   guessed library layout/glob/shell; 21 inherited measurement/gate functions
   unchanged. S2 failure comment7647475222, S3 launch7647609235.
   Based on P5 with unchanged eight product blobs. At most nine
   cases / 144 windows: TCP4/P16 Memory hash50, ping, get-miss;
   Embedded commands/request each get/hash50; TCP mixed50 Write/Sync group.
   Four AA/four AB pairs; 10000 batches/client, 3s target/15s maximum;
   preserve failed gates, no trimming or retries. No repetition of S1 GET.
   Embedded uses original pinned driver and each arm's exact default rlibs;
   CPU/PSS cover the whole process, no fictional service/client split or
   reactor/client-capacity gate. TCP additions are separate minimal helpers.
   Existing mixed50 alternates values. Independent preflight alone uses the
   existing I/O probe:32 changing SETs, v>=1, 1<=w+v<32, Write s=0 or
   Sync1<=s<32, replies and SIGKILL/reopen. Scope=preflight_only, never
   every timed window. Witness shortfall retains diagnostic windows.
   After first112 Memory/Embedded windows, four strictly adverse eligible
   pairs with median T<.95/CPU>1.05/P99>1.15 stop the remaining32 and
   record complete=false. Smaller stable negatives still oppose adoption.
   Exact-rlib/Embedded and group/recovery independent reviews plus readers,
   surface N/A, failed-AA/witness and synthetic144/112 scheduler controls
   passed; actual link/oracle/144 windows now completed above. No ELF/WAL uploads.
4. Correction: the default server dependency itself enables core fixed-clock
   and key-watch. S1 actual default closures match. Compiled capability does
   not mean runtime FixedClock use. Embedded Memory uses ByteStore::new,
   no injected FixedClock; retain default features. Prior claim that feature
   alone made the old driver nondefault was wrong. Old runner duration,
   sample count and CPU/AA scope still cannot replace current gates.
5. H x86 cross-check requested in comments7645750728/7645839838, no reply
   or frozen C window observed through08:35. Cancelled expansion of this P5
   after S3 counterexamples in7648368747. C never enters655. A's new
   counter-bank b01b52aa and typed Lua branches are separate; no stacking.
   Latest production still measured H pair, with3cc test-only additions;
   no C composition performed. A separate Counter study48949984427 is not C evidence.
   Shared diagnostics/engine/lib must retain H optional captures/report
   and A owner/runtime rules. A alone integrates and validates composition.
6. Old f0e607e9 DirectDispatch owner witness is absent from f1/P5/c776,
   not replaced by receipt or H report. It borrows actual enabled &mut Probe;
   receipt only proves Args/identity. Current disabled inner Probe already
   skips CONTEXT/Instant/CPU/restoration; f0e targets remaining scaffolding,
   whose optimized machine-code cost is unmeasured. Four-file inheritance
   check and preserved lifecycle functions sent to A in7646005731.
   No new f0e candidate or old-artifact rerun by C.
7. Name-tree/OR-AND hashes and normalization-only reuse stay unimplemented:
   GET/SET/mixed lack route folding; MGET repeats four bytes but buffer reuse
   crosses group/control lifetimes. Source reasoning is not runtime rejection.
   Args fixed-arity hypothesis closed without candidate: actual Args is a
   dual-slice Copy struct, no enum; 8d419fc8/756b20a6 already provide shared
   spans and inline extraction. GET/SET access each needed argument once;
   arity does not prove byte ranges. No unsafe shortcut or new experiment.
   A 1-physical/2-SMT-per-side x86 CI fallback is only a read-only design,
   not started; needs distinct physical domains and conservative physical-
   normalized client-capacity gate. It cannot replace ARM2+2 physical.
   Do not duplicate A/H observer, admission, clock or tracking research.
   db0 closure: ordinary non-0xff GET/SET borrow key, MGET borrows original
   views after marker checks; no registry/copy/lock, main already constructs
   MGET views. Encoding protects nonzero DB/binary-key isolation.
   Session closure: plain_command only three Option checks; ordinary Native
   skips transaction/control; PSYNC/SYNC and E/F names short-circuit cold paths.
   Three-byte route does not identify GET vs SET, so no exact ID available there.
   No mirror state/unsafe shortcut/cached ACL proposal. A notified7648129123.
   One bounded post-S3 structural review is active; no P6 or new build justified
   by evidence yet. Do not rerun old AA, P5 or fallback to seek a favorable result.
8. No C local service build/performance or CNB655 entry. Preserve lock
   inode265119. Old bbf behavior failure48920368978 remains historical;
   f1 success is a new result. No merge, new PR or fabricated acceptance.
