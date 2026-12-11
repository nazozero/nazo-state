# Session C checkpoint

Updated: 2026-12-11 14:16 UTC / 22:16 Asia/Shanghai. This is continuation state, not a substitute for the immutable evidence below.

## Current refs and ownership

- main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
- PR #158: open/draft; head `ff77e624151ad976ce7ef4440fe2a95b3e96c507` at takeover.
- C production framing: `perf/pr158-c-framing-20261211` / `63b30d939eba0785aacdc25cd98dbc58a2dced35`, tree `62fd3e91b93d263c03bdb7a80892e618d9a52e2c`; common oracle `c9b32086124474ee09d6bef354cb697ca807c9c9`; frozen baseline `3207c15d75d926846fde6d3e368d4de81a4dca3d`.
- C evidence: `research/pr158-c-network-results-20261211` / `9df58fb88a36c928713a3797f0d2caa7e4e4ed37`, tree `9984bf570972385724b994d3532089fd10ed59f8`.
- C framing study: remote `a8e41ae905b75113876976094acdb09fd9d3d646`; previous local `d241d0a616b3ba2295d336c327067d3f5b324c21` has the same tree `9fa0e9035837b1f2270872ae9e7eb2632d890280` and same parent `d87c9117633b9a8caf272d63bcb3dc1c6cd21665`. Publication identities differ; source does not.
- Independent continuation directory: `/workspace/scratch/17c12cd5c779`. New evidence worktree has local branch `session-c/resume-20261211` based on 9df58fb; only C may publish validated evidence to its original results branch. A owns integration, shared architecture, PR and main.
- Last read other-session comments: F7622857308; C takeover 7622773211, new hypothesis 7622915472, framing decision 7623021784, resource update 7623218745. Next comments: fetch with `since=2026-12-11T14:01:49Z`, retain IDs and read only new/changed bodies.

## Verified and retained

- Framing product CI `48789423828` succeeded: correctness `149998218445`, default ThinLTO release `149998218723`. Optimized/native-service jobs were skipped. Local logs remain under `/workspace/scratch/91118b4d932f/framing-product-ci/`.
- Original network results `b949ec69` and repeat run `48774323348` are complete and archived. 9df58fb contains all three original repeat ZIPs (24,378,952 bytes), 504 measured rows / 252 pairs, 2,011,192 independent consistency checks, original AA/sample-cap failures and 96 durable reopen observations. Do not rerun them.
- Tracking peer on single reactor had local positives; SMT-none T0.969064/CPU1.015461/P991.048890, Write cap/short windows and Sync AA failures prevent general adoption. SmallVec n9 TCP4 T0.991097/CPU1.008957/P991.028333, n8 AA CPU1.051280 fail; no general adoption. Header/other previous chain conclusions remain unchanged.
- Framing extracted common oracle 4+4 and 560 allocation/directory observations are already archived. All-Some descriptors 3n+1 -> 2n+2; two Vec allocations remain. These are mechanism evidence, not measured server RSS or TCP benefit.

## Actual unfinished work

1. Framing study `48791883188` completed at 14:02 UTC as `completed_diagnostic_aa`. All 504 measured + 12 functional windows exist; no duration/count shortfall. 873,174 raw/pair/protocol checks and 12,946 source/Cargo checks pass, no analyzer repair. Each ELF passed 101+45+36 protocol cases; 48 measured durable reopen records. Full evidence is in sibling `pr158-session-c-framing-results-20261211/`; original ZIP 12,665,152 bytes / SHA256 `3b378fd6c8e623e2ebaabffbdbb878172633d58927af6645b4798a925ed75ca2` has been restored and verified from four parts.
2. Decision is HOLD. n340/341 have local consistent benefits, but n511 loses throughput in all six pairs and n512 worsens client/total CPU and P99. n4 A/A client CPU median 0.930133 fails; all other case medians meet original bounds. Full table and all negatives retained; do not rerun until green or choose product thresholds by benchmark width. A was notified in 7623021784.
3. The candidate/profile has only frozen-3207 full-feature O3 evidence, with LTO-off/CGU128 from the recorded build environment, not verbose rustc args. ELF bodies absent. P16 is closed-loop batch latency; persistent modes time reads. These scopes were not upgraded.
4. New independent RESP3 spans hypothesis was registered before implementation (7622915472). Worktree `/workspace/scratch/17c12cd5c779/nazo-state-c-resp3`, branch `perf/pr158-c-resp3-spans-20261211`, parent 3207. Only lib.rs + resp_codec.rs currently changed; unpublished. Preserve public normalize_request API, reuse encoder-known payload ranges, remove Connection's second parse. No Engine/catalog/Lua changes. Current PR ff77 codec blob equals parent `63c6e6266b23ae9cf009fc846a521e8fca86528b`.
5. Independent review identified peak-live memory overlap of the new spans with Frame Vec. Test the complete old/new path before any adoption. Candidate module harness prepared under `resp3-checks/candidate-v1`; compilation has NOT executed because shared heavy.lock is busy. Two nonblocking flock attempts and direct fcntl check observed contention; no lock bypass. A separate complete-parent codec cross-oracle and allocation probe are being prepared.
6. New TCP plan preparation is isolated in `resp3-study-prep`: 24 cases / 576 windows / AA6+AB6 / 3 sec, extended attribute/streamed/chunk forms plus ordinary/P16/TCP4 and actual Write/Sync changing-write controls. Candidate identity remains a required placeholder: no execution or performance claim. Reviewed builder will gain only -vv for actual rustc feature/profile checking, with original bytes preserved. Only advance if mechanism/correctness review warrants it.
7. Shared collect::execute scratch reuse remains a source hypothesis only and was handed to A (7622915472); do not change Engine::pipeline_in without coordination. Reactor schedule-bit merging is unimplemented; syscall spinning/read size changes have explicit latency/memory tradeoffs.

## Resource and tooling boundary

- No C local Cargo/build/performance job is running; no heavy.lock held. Existing C source worktrees under `/workspace/scratch/8dd9d871cc6a/` and previous evidence under `/workspace/scratch/91118b4d932f/` remain intact.
- Local observed topology is unsupported (no thread_siblings_list); schema fixtures are never runtime fallback.
- At takeover workspace had 273 MiB free. A lazy Git object read of unknown ff77 attempted a network fetch and failed ENOSPC; no source/result change. Subsequent observed free space ~1 GiB. Avoid implicit promisor fetches/large raw prints; use exact API files or existing objects.
- Two independent read-only reviews are checking remaining TCP scheduling and RESP parsing costs. They may identify follow-up hypotheses, not accepted optimizations. D owns command identity/catalog/Lua; do not duplicate those studies.
