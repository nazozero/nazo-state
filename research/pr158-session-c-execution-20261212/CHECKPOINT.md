# Session C — PR #158 checkpoint

## Identities / responsibility

- Main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
- Latest observed PR: `320c490e56b1dcd6e3acc495cada24bfa1208755`.
- C frozen parent: `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`.
- A integrates; C does not merge or open another PR. No local performance load.
  Shared heavy lock `/workspace/scratch/nazo-state-pr158-heavy.lock`, inode
  `265119`, must not be replaced. A's default-build SIGKILL already excludes
  repeating that local path or relabelling CGU128 as default (7639589370).

## Independent products

| Product | Direct child of e08 | Decision |
|---|---|---|
| Plain dispatch skips duplicate outer effects collector | `d7553f347a775dc0c4da8552094f81f189e6fc17` | **HOLD** |
| Private Counter repr(C), unchanged 288 bytes/atomics | `dd01a199969b252b028e69e1d91aa69b3b14075d` | **HOLD** |
| Direct one-use MGET callback | `5b8d62b06a495fdf238ff95356f24bc67c4725d8` | Performance running; not adopted |

No Args/runtime/owner changes or other leaves are combined.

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

## MGET outstanding acceptance

Frozen study `f12aa59d96177a8290d3fff0401c5c27316beba2`,
[run 48915725586](https://github.com/nazozero/nazo-state/actions/runs/48915725586),
job `150442090799`: default x86 parent/MGET only, 12 cases/192 planned windows,
unchanged eight-case oracle. Product blob is verified equal to 5b8d62b.
Build child wall/CPU/max-RSS and ELF size are recorded. Parent dependency build
versus candidate reuse prevents isolated build-cost ratio claims.
Ordinary CI `48915725613`: 16 success, 2 configured skipped, no failure.
Do not infer the default run's internal phase from its combined long step.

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
- A tick resolved exactly: `d62fbdf32aedef22ec9627112bf7cfaf17e298b8 ->
  bd5aeaca23c773cf7d9e60a02d589037df0b95d7` changes client Registry fetch_max,
  not access::seconds. H clock counts/limits at comment `7641942064` are inherited.
- D `c75287c8` covers lazy reactor Lua completion polling, not client tracking
  Weak::upgrade. H lookup/combination negatives `7641839857` are inherited.
- Source exclusions: ordinary batching/receive/send helpers unchanged;
  successful GET/SET/MGET compact metadata once, full catalog zero; borrowed
  replies unchanged. Old main cannot accept 64-key MGET (ARGS=64 includes verb).
- Static rejections: turn-end stats break cross-client causal observation;
  load/store addition loses stripe/reset updates; deriving calls from histogram
  fails concurrent RESETSTAT (old calls=0,histogram=1 can persist after both
  finish). These are source/abstract-state conclusions, not service experiments.

## Next

1. Read new MGET summaries once on completion; distinguish controller,
   correctness, AA/resource limits and performance. Retain every negative.
2. Send final C product decisions/evidence to A. Proposed adoption must be
   checked against latest PR composition; no leaf is currently approved.
3. Severe main-to-PR ordinary TCP regression remains unresolved by the two
   completed C leaves. A/H continue their separately owned general-path work;
   C does not duplicate it or claim the regression has been eliminated.
