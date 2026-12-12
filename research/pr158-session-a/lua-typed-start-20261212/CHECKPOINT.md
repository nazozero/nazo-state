# A: Typed Lua checkpoint

- HOLD: code `69f03ca2bfbaf3a4fc5c4c6b986ad9df31309eca`, tree `b5d3f9ccd0408e74fc3bad46b18a9065285a5636`; common `c75550b1206f1d1df42e9cf240e50b9f990b847a` retains eager behavior. Static review accepted; neither new arm compiled/run. This docs successor changes no Rust.
- Inputs: verified Task `b0f9f2371c441639e4c199aa22f83372d9d969ee`; typed WIP `7895f6310ea8d7771b5f94e2d447cd102b1989d7` over `91f726d6cdacb2f4f89d44250d5e31c700a3e671`; affinity common `56abe8f1fe239315405e475c7af3efd0f1074f4d` -> fix `c1bdd8949bbadd1fbd4c714c76830fded592d463`. Only the eager prerequisite has actual evidence: [Task checkpoint](../lua-task-ownership-20261212/CHECKPOINT.md).
- Decisions: keep configured state/affinity without a source factory; borrow typed source at first offload. Register original JH before ready; ready precedes Source. Permanent closure fences startup; outer owner joins after producers exit. Capture failure keeps eager inheritance. Ordinary KILL and failed SAVE remain reversible.
- Error timing moves from bind to first Lua use. Pre-spawn failure owns no handle and may retry; postspawn failure retains one handle and is sticky. Task guards cover pre-send rejection and accepted Source panic.
- Old D c75287c8, stored factory/source-scope join and old 4b completion optimization remain unadopted; no old experiment repeated. Added mask/state, capture, ready and per-Task busy Arc costs remain unmeasured. Ordinary E/F qualification is unchanged; no zero-cost claim.
- [Linux contract](https://man7.org/linux/man-pages/man2/sched_setaffinity.2.html): accept kernel-permitted intersection after successful set; retain genuine errors. Old strict equality rejection removed. New control unexecuted.

## Pending

- Common 4 shared Task controls; candidate 29 unique Linux controls: start 11, work 4, safe lifecycle 8, runtime 3, ownership 3. Bodies/PHASE match; fixture adapters differ. Metadata full/minimal/lua-only, warnings denied. No CI launched here.
- Require actual first-dispatch worker/sender absence, real Source exit/join, first Native reopen, exact slot return; restoration needs >=2 eligible CPUs and narrowed=true; intersection needs actual EINVAL/strict-subset evidence and final intersection=true. Missing preconditions give no observation.
- Exclude legacy kill_then_stop_joins_a_busy_lua_owner_with_its_original_completion and terminal_kill_covers_queued_and_claimed_infinite_scripts.
- Next: remote frozen selective gates, then fresh equivalent default-release ELF comparisons. Independent leaves do not prove combined benefit. Prior detail stays in Git history.
