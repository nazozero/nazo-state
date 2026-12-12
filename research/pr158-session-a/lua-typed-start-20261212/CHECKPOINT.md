# A: Typed Lua checkpoint

Correctness PASS; default-performance HOLD; not on PR #158.

- Tested public common `38b123013f779095fa84412977e8d898cbe7872e`; final candidate `d8f3ac0c83e8278269c8548c3ccb9952272e6f4e`, tree `ec26e31be02a3621f57ad8dc62e4d6dc07d1ae0c`. Performance stays bound to these sources; docs add no tested ELF.
- Verified eager Task input `b0f9f2371c441639e4c199aa22f83372d9d969ee` has its independent 3-counterexample/4-pass receipt: [Task checkpoint](../lua-task-ownership-20261212/CHECKPOINT.md). Final candidate's 700 Rust blobs equal its product layer; prior typed/affinity inputs remain in Git history.
- Decisions: retain configured state/affinity without a source factory; borrow typed source at first offload. Register original JH before ready, and ready before Source. Permanent closure fences startup; outer owner joins after producers exit. Capture failure keeps eager inheritance. Ordinary KILL and failed SAVE remain reversible.
- Error timing moves from bind to first Lua use. Pre-spawn failure can retry without a handle; postspawn failure is sticky and retains its handle. Task guards cover pre-send rejection and accepted Source panic.
- Old D c75287c8, stored factory/source-scope join and old 4b completion optimization remain unadopted. Added state/mask, capture, ready and per-Task busy Arc costs remain unmeasured. E/F qualification is unchanged; no zero-cost claim.

## Verified selective gate

[Run 48945389593](https://github.com/nazozero/nazo-state/actions/runs/48945389593), attempt 1:

- Behavior job 150539877973: common 4/4, candidate 29/29 unique Linux controls (start 11, work 4, safe lifecycle 8, runtime 3, ownership 3). All-features O0/debug0/CGU128/LTO-off; zero timeout/stray/unrun/incomplete. Shared bodies/PHASE and per-arm fixture locks passed.
- Metadata job 150539877748: full/minimal/lua-only non-test lib+bin checks passed at O0/debug0 with -Dwarnings; no diagnostics, tests or benchmark execution.
- Source controls proved worker/sender absence before real dispatch, exit/join and slot return; runtime controls passed first Native reopen. Affinity restored the four-CPU worker mask while the producer kept one CPU (narrowed=true). Kernel intersection had strict-subset/intersection=true/parent_unchanged=true evidence; unavailable/empty masks retained EINVAL 22. No precondition-failure exemption.

Exclude legacy kill_then_stop_joins_a_busy_lua_owner_with_its_original_completion and terminal_kill_covers_queued_and_claimed_infinite_scripts, plus the established network-fault cases.

Next: fresh equivalent default-release ELF comparisons, including startup/resources. Independent leaves do not prove combined benefit. Reuse the existing CI logs/artifacts; prior detail stays in Git history.
