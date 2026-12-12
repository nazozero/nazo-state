# Restore the healthy Lua task destruction boundary

## Status and cause

This is an independent corrective source pair on PR head `9208a473f10795ac6298f92698366687f83a1f9e`. That head contains the separately verified accepted-first-Task Source-prelude repair. This packet has only been source-reviewed and formatted; no compiler, product, unit test or performance process has been run by its author. The ownership tuples below are explicit predictions to test, not measured results.

The Source-prelude repair moved the first receive outside `EngineSource::with_engine`. Its replacement loop now receives the next Task before ending the current iteration. In the healthy path, `waiters`, `delivery`, and the partially moved current Task consequently remain live across that receive. The original pre-repair `while let Ok(task) = receiver.recv()` ended the body and dropped those values before receiving again.

The live `waiters: Arc<Waiters>` is material: Waiters owns the sender, while the worker owns the receiver and this strong Waiters lease. After one successful task, dropping all external runtime owners cannot disconnect the channel. The worker can retain its Source and thread while waiting for another task. It also retains the old completion queue and two Wake references (the Task tail and Delivery's remote notifier). A Source view that has not yet been entered would not prove the absence of these execution resources; this separate bug occurs after a healthy task.

The previous four Source-prelude/work tests exercise panics, rejected dispatches, surviving reactor connections, and accepted-task prelude failure. They do not contain a healthy-task-to-idle destruction oracle. Their prior success remains valid within that scope and does not refute this newly identified path.

## Production correction

`production-only.patch` contains one semantic change in `work.rs`: move each current Task into an inner block with `let mut task = task`, execute the unchanged task body there, then leave the block before `receiver.recv()`.

This restores all three destruction boundaries together. Adding only `drop(waiters)` would leave the previous Delivery and Task tail alive. The body still returns the real Connection/Permit through Finished, releases busy, and wakes the original slot. On panic it still drops the receiver before releasing busy and waking. The accepted first Task remains outside the Source callback until its view is entered, preserving the newly fixed prelude-failure path. There is no new field, allocation, worker, queue, lock, branch, counter, or production failure policy.

The scope indentation expands the textual diff; it does not rewrite the execution algorithm. Rustfmt also wraps the existing catch-unwind expression at the deeper indentation. `production-fix.patch` is the exact common-to-fixed source delta including this same scope boundary. Both arms contain identical test hook code and identical test file bytes.

## Precise new shared oracle

The new test is `script::work::tests::healthy_task_releases_runtime_delivery_and_task_tails_before_the_next_receive`. The entire previous 15,973-byte work_tests.rs is an unchanged prefix. Both arms append the same test and use a cfg(test) observer at the same logical point: the healthy task body has finished, and the next receive has not begun.

The observer captures Weak references only. It reports strong owner counts without upgrading them, then waits on a test-owned control channel. The test retains these baseline owners:

| Resource | Test-owned baseline | Predicted 9208 control at boundary | Required fixed boundary |
| --- | ---: | ---: | ---: |
| Waiters | 1 | 2 | 1 |
| Completions | 1 | 2 | 1 |
| Wake | 2: local handle and outer Delivery | 4 | 2 |

The worker is stopped at this known boundary before the test reads the tuple, so there is no timing-window inference. The test also consumes the one real Finished, verifies its slot and flags, flushes and reads the exact `:23\r\n` EVAL result, drops its connection, observes EOF, and proves its Permit and busy claim are retired. This is a healthy command, not a deliberately panicking task.

Next the test drops its external Delivery, Wake, Completions and Waiters. The predicted remaining control counts are `(1,1,2)`; the fixed counts must be `(0,0,0)`. The original control receives an explicit test-only loop-exit instruction to clean up the already observed erroneous cycle. The fixed arm receives false and must execute the real `receiver.recv()`: only destruction of the real sender lets it exit naturally. Both paths then prove the Source lease retired and all three Weak references can no longer upgrade.

Only after this cleanup does the test assert the recorded boundary tuple. The intended original failure is a direct assertion at work_tests.rs line 598, column 5, message `healthy task owners must retire before the next receive`, with left `(2, 2, 4)` and right `(1, 1, 2)`. This exact source location is pinned in source-pins.json. Any different tuple, failure location, panic, timeout, missing observation or incomplete cleanup must be rejected by the gate as an unvalidated result.

Three markers preserve the distinction:

- `HEALTHY_TASK_BOUNDARY` records the observed resource tuple, verified response and retired Permit, plus whether the observed tuple permits natural shutdown.
- `HEALTHY_TASK_AFTER_EXTERNAL_DROP` records owners after the external runtime handles are dropped.
- `HEALTHY_TASK_TERMINAL` records the Source and Weak-owner terminal states, `natural_shutdown`, and `forced_loop_exit` separately.

The fixed arm is acceptable only with `natural_shutdown=true` and `forced_loop_exit=false`. The parent control's forced cleanup is not a claim that the original production worker can retire naturally. It prevents the negative test from intentionally leaving a live cycle after its precise measurement. The test hook compiles out of production.

All deadlines are labelled infrastructure watchdogs. A watchdog is never a reproduction of the resource ownership regression. The control's accepted outcome must be the exact direct tuple assertion, with exit 101, one actually run/failed test, and the complete expected boundary/drop/terminal observations. The fixed outcome must be one actually run/passed test with exit 0 and natural retirement.

## Minimal actual gate plan

Reuse the reviewed Source-prelude gate helpers and frozen full-default O0 contract. Run the parent first, retaining its precise new negative result; then run the fixed arm. Each gets a fresh target, actual full-default feature closure, real Cargo fresh=false local producers, actual rustc --cfg/profile/source verification, a retained and roundtrip-verified complete ELF body, and independent owned test subprocesses.

Run exactly the four pre-existing work tests plus this new healthy-task test in each arm. All four previous tests must pass in both arms. The parent new test must produce the exact ownership failure above; the fixed new test must pass. This is ten actual test executions: nine passes and one retained direct original failure, not ten passes. No normal build or benchmark is needed to establish this correction, and no O0 result is a performance claim.

Complete source manifests are refreshed from actual 9208 without touching unrelated source. Each planned leaf changes only work.rs, work_tests.rs and its source manifest. Private Git indexes produce reviewable trees without creating commits or refs. Root must publish the actual leaves and supply their commit IDs before the CI helper is frozen. The source helper and raw evidence from the previously successful four-test gate remain retained; this packet does not rewrite that history.

Lazy-worker research is paused until this corrective ownership gate closes. The unadopted Arc/completion/callback candidates and the independent EVALSHA pair are not combined here.
