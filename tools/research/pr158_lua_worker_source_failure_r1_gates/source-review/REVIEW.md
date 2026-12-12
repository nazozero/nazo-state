# Accepted first Task: Source prelude failure gate

Base: `c776ac89d4a645539c3fa47358a83733aeb9d73c`. This packet is source-only: no Cargo invocation, no executable, no actual failure/pass result, and no published object/ref.

## Common oracle

The two arms have byte-identical `work_tests.rs`. The original three tests remain byte-identical. The new fourth test `script::work::tests::accepted_task_is_retired_when_source_panics_before_entering_its_view` first obtains the original busy claim and successfully dispatches an actual Connection plus Permit. A test EngineSource then pauses its named Lua worker before invoking the view callback. Only after successful dispatch and observation of busy/active=1 does the oracle permit that Source to panic.

It requires one failed Finished for slot 2; false worker/offload flags; wake of both slot 2 and an independently registered waiting slot 19; false busy; a ready Worker pause; permit retention until Finished destruction, then socket EOF and active=0. It then proves the original published sender is disconnected and cannot accept a second task, without creating a fake completion, leaking a permit, or resurrecting a worker. A test guard explicitly destroys the uncalled Source callback (and its captured Receiver), then records that destruction. After releasing the panic, the oracle waits only for the worker's Source Arc lease to retire, with a separately labelled infrastructure watchdog. It then reads completion/wake/busy/active once and directly asserts the terminal result. A target failure is valid only after this deterministic producer-retired observation; a watchdog failure is not accepted as the regression. A drop guard releases the Source on early assertion failure. Source/Waiters Arc counts must both be one.

On unmodified c776, source inspection predicts the accepted task is dropped with the Receiver before entering the per-task catch, leaving busy=true and no Finished. The expected direct terminal tuple is (finished=0, busy=true, active=0), versus fixed (1,false,1) before Finished destruction. That is a prediction until the original arm is executed. The original arm must run first; its raw exit/output are retained even when the expected failure is reproduced. Do not count zero-test build failures as this reproduction.

## Independent eager-worker correction

The fixed arm still eagerly allocates the original channel and spawns the original thread during install. It receives the first Task before calling the Source and holds that Task outside the callback. The callback owns the Receiver: if Source fails before invoking it, closure destruction closes the Receiver before the outer catch publishes the failed Finished and releases/wakes the claim. This avoids the try_recv/Receiver-drop race, in which a concurrent try_send could have accepted a task after an empty try_recv.

Once the callback starts, the existing per-task body, receiver-before-release panic ordering, completion, wake, and test panic hook remain in that callback. In particular, failure release still occurs before the panic unwinds through Source. Moving it after arbitrary Source destructors could introduce a new wait/reentry dependency and is deliberately avoided. The first-task Option is consumed once outside the recurring receive iteration; no new Mutex, Arc, channel, or per-task Option lookup is introduced.

The Source view creation time moves from thread startup to the first accepted Task even in this eager corrected arm. That lifecycle correction is a separate baseline and must not be credited as a benefit of deferred thread/channel creation. Normal compilation, cold constructor/first-use totals, and ordinary-command performance remain unmeasured.

A safe implementation of the generic `with_engine<R>` cannot fabricate arbitrary R without invoking its FnOnce callback, except divergence/panic. The failure recovery nevertheless also handles a return that leaves the first Task untouched. Deliberate forgetting/leaking of the callback or abort is outside unwind cleanup guarantees.

## Gate plan and boundaries

1. Freeze common and fixed source leaves with complete refreshed manifests; the packet hashes alone are not complete source manifests.
2. Compile each arm separately with full default features using the already reviewed bounded owner/fresh-first-party evidence contract. Preserve actual rustc/Cargo output, exit, source/lock identity and test ELF bodies.
3. Run the new exact test on original first. Preserve its expected assertion failure if observed. Run the fixed arm's exact new test and the three original work tests. Test discovery/listing must prove four actual matching tests; no ignored/filtered target is counted.
4. No-Lua production build remains necessary when the subsequent lazy starter touches cfg-dependent runtime/reactor signatures; this isolated work.rs change itself is behind the original Lua module cfg.
5. This gate establishes lifecycle correctness only. It does not establish a performance benefit or accept the upcoming lazy worker candidate.

`source-pins.json` is the current formatted source identity. `draft-r0/` preserves an uncompiled earlier design that incorrectly delayed task-panic release until after Source unwind; it is not a measured negative result. `source-pins-draft.json` refers to that earlier draft and must not be used as the gate input. `draft-r1-timeout-oracle/` preserves the unrun earlier oracle that waited for a completion until deadline; it was rejected during review because timeout was not a precise lost-Task negative. The current oracle records SOURCE_PRELUDE_TERMINAL only after producer retirement and directly asserts its tuple.
