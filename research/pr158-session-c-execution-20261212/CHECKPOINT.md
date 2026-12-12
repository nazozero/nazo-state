# Session C — PR #158 checkpoint

## Identities / responsibility

- Main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
- Latest observed PR: `3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a`,
  parent c776ac89, tree `240513d39ad668c7f80ec7def70b89b473224e58`
  (observed 2026-12-12 08:35 UTC). This adds pause-frame-boundary tests,
  test-only hooks and evidence. PR correctness48952877678 and
  Redis48952877708 completed success.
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

| Immutable native dispatch | `593384296395e922392b1c5e895fc769dee1e842` | **Source CI pending; no default performance claim** |

No other C leaves are combined; Args/runtime/owner semantics are unchanged.

Full earlier metrics, exact artifact digests, failures and local evidence paths remain in [c316d25e](https://github.com/nazozero/nazo-state/blob/c316d25ec444245134072c7700c49f7613736c00/research/pr158-session-c-execution-20261212/CHECKPOINT.md). Reuse these references; do not re-download or reprocess old artifacts.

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

## Active D1 and next actions

Source593384296395e922392b1c5e895fc769dee1e842, tree dbfc0b8d4d255983c5ce4052f62194ef68f5db9b,
direct parent3cc. Branch research/pr158-session-c-dispatch-id-20261212, workdir
/workspace/scratch/96bf9c3c9758/nazo-state-c-dispatch-id. Native head/tree/clean verified.
Eight product files+manifest; ordinary48956405417 pending. One immutable NativeCall
lookup drives both integer dispatchers and observation. No Cell/OR-name match/ordinal
pass/group outer N+1. Current catalog/family, Args/runtime/owner, H capture/report,
error identity, FnOnce and finish/clock order preserved by independent source review.
Default/minimal ID counts697/395; visible engine70/70,commands237/223 literals all
covered. Five metadata tests and six macro controls added; isolated language stub6/6
passed1.100.1, not a product build. Actual1.100.0 CI and performance remain required.
Coordination7648693816/7648965220. P5 remains not adopted; its x86 expansion stopped.

Write correction7648603846: default Write/write-group uses main-task reactor::serve,
Memory/Sync uses named admission workers. S3 incorrectly required>=2 named workers
for Write. Keep old Write diagnostic, no P5 rerun/requalification. Prepared D1 study
has source-derived mode gates: main task CPU/affinity/start ticks for Write; TCP4
Memory/Sync two active named workers+two observed physical endpoints; TCP1>=1active.
Old S3 only recorded endpoints. Short preflight retains no CPU-activity-tick gate.

New study workdir nazo-state-c-dispatch-id-study / branch
research/pr158-session-c-dispatch-id-study-20261212 prepared; publish only after
source CI. Max21cases/336windows:12ordinaryTCP+hash50/PING/miss3+Embedded dualAPI
get/hash504+Write/Syncgroup2. FourAA/fourAB,10000batches,3s/15s,no retry/trim/AA
subtraction. First304windows, same adverse-stop then32. NativeARM2physical server+
2client, sequential actual default builds/exact rlibs. Pure reader/plan/geometry/
scheduler controls passed; controller1d21335db096ad1136d61729f4cd2529d7b7c82cce82191d88443d2ce21eed95.

db0/Args/Session/Connection source closures: ordinary keys/views borrowed; no repeated
argument reads, registry/copy/lock, whole Connection copy or per-command large init.
Session three Option checks, no exact short-route ID; shared ACL/pause/tracking not
cached. Detailed negative boundaries/comments7648129123/7648603846 and c316 retained.
A Counter48949984427 and Lua/owner work separate; C claims no result or composition.
No local service build/perf/655 entry; H owns655. Preserve lock inode265119 at
/workspace/scratch/nazo-state-pr158-heavy.lock. No native push retry after original
failure; whole-file executor-to-tool transfer and native exact-tree verification.
A integrates; no merge/new PR. Severe main-to-PR ordinary regression still unresolved.
