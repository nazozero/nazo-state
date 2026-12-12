# A shared cold reaper checkpoint — 2026-12-12

## Frozen source and decisions

- Base: 002031995426884a75118843e8f2d5519ceb1d58. Current source: ab9e76c9a900626216aa58f05d7d1731c5f814ab / tree 56f251945ad15417ee6ff975b691bea398ba2e62. Source SHA256 33500c8ce4829343114042451b49723e22278687a99d099c771b247aa56990fd; tests e2d72ab57761773ad23dd56cf027664bf8ffe52fae5ebdd262653f8a7bb05ece.
- Research only; no product, Waiters, F-container, lifecycle/shared integration, or native-probe wiring. Suggested service field remains `reaper: Reaper`; default initializes no state/thread.
- Fixed Receiver/Cluster Weak slots. register binds only; activate must succeed before the module's first dynamic spawn; notify only coalesces dirty+wake. One worker captures only its own state, calls outside that lock and Source/View/work guards, and releases upgraded owners before ordinary sleep. Pending requests a 25 ms recheck independently of service poll; this is not a hard realtime or memory bound.
- Adopted panic fix: close scheduling and carry both the upgraded owner Arc and original callback payload into the actual JoinHandle. Rejected old close→drop(owner)→resume sequence: a last-owner Drop panic can dispose the original payload prematurely on the worker. Normal successful callbacks are unchanged; the extra Box exists only on callback panic.
- Terminal join preserves self identity and actual TLS wait, publishes sticky failure/notifies before payload disposal, and may unwind if that disposal panics. Arbitrary recursive double-panic/abort or infinite Drop is outside the guarantee.
- Module contract remains independent: consume module handles only on native Exited, retain module panic payloads and fence further spawn after failure, then dispose through an external terminal owner. Weak registration is not resource ownership; Reaper Drop only requests stop.
- Required outer ordering outside producer/Source scopes: actual Failover.join → Reaper.request_stop/join → Follower permanent stop/joinReceivers. Do not close activation early while SWITCHING can still configure. Cluster's spawn fence/manager dependency remains for F validation.

## Actual evidence

- Original dd517f1be8917f7a42177695628a7c437ff88963 / tree 503bfefd279361de11bdc372994ebf377544d762: nine exact std-thread cases passed; build0.866 s/maxRSS160668 KiB. Original receipt remains /workspace/scratch/4d4e8a4886fb/cold-reaper-dd517-r1/receipt.json. This source predates the carrier fix.
- Current ab9e76c9: all twelve exact cases in separate processes passed, zero timeout; Rust1.100.0 O0/debug0 std-only, CPU8, shared heavy-lock inode265119. Build1.117 s/maxRSS165924 KiB; ELF SHA256 63858bd4e1b6d992b76796a837287e3f89831bc24857ac9741a59ae5043cd1c3. Receipt /workspace/scratch/4d4e8a4886fb/cold-reaper-ab9-r1/receipt.json and adjacent original logs. Disk preflight, physical4MiB reserve, per-case executable hashes and clean source checks applied.
- Original nine test bytes are unchanged. Added controls prove TLS-destructor self-join rejection while an external join owns the handle; payload Drop reentrant sticky observation plus its own panic without stranding an existing join waiter; and last-owner Drop panic with both owner and original payload disposed only after real terminal join/publication.

## Platform CI and next

- Dedicated branch research/pr158-a-cold-reaper-ci-20261212; workflow .github/workflows/pr158-a-cold-reaper-ci.yml. Minimal CI tree has only that workflow, ci.py/ci.rs in this directory, and the two reaper source files. The thin Rust entry uses #[path], without copied/rewritten source, Cargo, libc, whole-repository build, or artifact upload.
- Ubuntu/macOS/Windows, exact Rust1.100.0; build timeout180 s, enumeration/each exact case30 s, exact twelve-case identity, source and executable hashes in job logs. Python/YAML/path/test-list static checks only were run locally for the CI harness; the twelve-case native gate above is separate.
- Public frozen source: 36833583baa3147f37a2c96b219f9c68a8eae96e / tree ee10a2bcf56ea108b43c554e7a75ce9e926830b0; the two source SHA256 values above are unchanged.
- Linux/x86_64 and macOS/arm64 each passed all twelve exact cases in run https://github.com/nazozero/nazo-state/actions/runs/48926144197 (head c712f2be1f44b5eb31dd3141ffc143e0eb1e86c4; jobs 150476995242 / 150476995476), Rust1.100.0 O0/debug0 std-only, zero timeout.
- Original Windows checkout converted LF to CRLF and failed source identity before compilation (zero tests). Precise LF attributes and a Windows-only matrix fixed checkout without source changes: head f33843603fff1d185b804a79585edb8b3041bafe, https://github.com/nazozero/nazo-state/actions/runs/48926743763/job/150478985760, twelve/twelve exact cases passed, zero timeout; original Linux/macOS gates were retained.
- Product remains unwired; F module semantics/resource bounds and full product integration remain pending. These three OS gates establish std-thread correctness only, with no default-release performance claim.
