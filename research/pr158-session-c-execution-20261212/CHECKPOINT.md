# Session C — PR #158 checkpoint

## Identities / responsibility

- Main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
- Latest observed PR: `c776ac89d4a645539c3fa47358a83733aeb9d73c` (H pair).
  PR CI `48937466697` and Redis compare `48937466629` were running/queued.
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
| Dispatch receipt, parent f1b59373 | `4b839b235e405fb5a43236d471cbef7ad00c953b` | **Default study running; not adopted** |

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

## Next

1. Four completed C panels have no adopted leaf. Severe ordinary main-to-PR
   TCP regression remains unresolved; retain each positive and negative cell.
2. Current isolated receipt P5 `4b839b235e405fb5a43236d471cbef7ad00c953b`
   is a direct child of f1b59373, tree
   `6c65a49279453438d5c1fc41e1e89b5fd884fe25`. C branch
   `research/pr158-session-c-dispatch-receipt-20261212` head
   `a5d57e98d0e068a181dcf197291a300f8b95a913` has exactly that tree.
   Ordinary CI `48936299553` passed 16 jobs, with two conditional skips.
   P5 preserves one original match/body
   per arm: single literals record a const index, OR selects an index only
   with a receipt. Prefix/wildcard bindings, guards and cfg stay original.
   The ordinal match and fixed 96-entry table were removed before performance
   publication; six existing semantic controls remain byte-identical.
3. Prior receipt source gates remain traceable, with only one first-failure
   job log read per failed revision. P1 290e0de1 / CI48933587095 /
   job150501492894: unused test macro import; removed. P2 85f7bb9f /
   CI48933918359 / job150502644550: unused guard-only prefix rebind;
   P3 added explicit discard and control. P3 f34ed9bf / CI48934357095 /
   job150504086286: test cfg(all()) triggered non_minimal_cfg; P4 uses cfg(test).
   P4 `8f15fa25` / head d389bf45 / CI48934783794 completed success:
   16 successful, native-service and optimized-correctness skipped. P4 had
   no performance study; its passing CI does not validate P5.
4. Frozen default ARM study S `99fb708241bee56d335e764388159dd0a5c48365`
   (tree2813dedb) is published; run `48937970992` is in progress. S normal
   CI `48937970930` also runs under existing repository rules. Do not push
   this active branch or silently change its f1 baseline to latest PR head.
   Reuse 77b controller/oracle/driver; 12 cases / 192 windows, 10000 batches
   per client, 3s target / 15s maximum, minima over all eight stage/case rows.
   All eight product source blobs equal P5; only six study files and their
   manifest entries were added. No current performance result or adoption.
   At completion obtain only the new four small identity/summary/oracle files
   once; retain failed AA, insufficient batches, client-bound and adverse cells.
   Only if favorable: use existing hash50 for a guarded OR, default-feature
   Embedded commands/request get/hash50, and actual mixed50 Write/Sync group.
   Old embedded build enables fixed-clock and cannot serve as default evidence;
   hash50 does not enter the real ordered group. Raw Engine/combination gates stay.
5. Read-only comparison with A's a7e2092a found three shared product files:
   diagnostics.rs, engine.rs, lib.rs. A must retain H's separate optional
   effects capture at both execution boundaries and report optimizations;
   add receipt without overwriting those blocks. Latest c776 includes only
   the measured H pair; no actual C combination has been done.
   Generated name trees / OR-AND hash folds remain unimplemented; static
   Native mean probes 1.220779 -> 1.266955 / 1.258297, worst miss 9 -> 11 / 12.
   Normalization-only reuse stays unimplemented: GET/SET/mixed have no
   route fold; MGET repeats four bytes but reuse extends a 32B buffer lifetime
   across group/control boundaries. This is source reasoning, not a perf rejection.
   Do not duplicate A/H observer/admission/access/tracking/clock research.
6. No C local build/performance or CNB655 entry. Preserve heavy lock inode265119.
   A alone integrates. Parent bbf behavior failure48920368978 remains a real
   historical failure without obtained traceback; f1 success is a new result.
