# Lua callback cell R1: frozen, sequential semantic gates and original normal artifacts

This kit is source-only. Its author has not compiled a crate, executed a product/test/benchmark, published a ref or dispatched CI. Root owns review and publication. A source identity or static helper check is not a successful gate.

## Exact independent product pair

Both source leaves have sole parent c776ac89d4a645539c3fa47358a83733aeb9d73c (tree a3f328bb3c94eb1d1337841874361bf4d675f60d).

- Parent: 9c8b6bf43b88364c5d1d341b44398752594feb82; tree 0b0b2b34b85bf331e964c5e1dc48ee95a6873b48.
- Candidate: 74d5fa945504ef6147507d8ed314f8564dda221c; tree d3c1121647b14bd1533541199ed5dc414ec3b5c5.

Both complete source manifests have 2727 entries. Parent adds the identical public external oracle and refreshes its manifest. Candidate adds that oracle and moves the existing Weak owner and active-thread guard from a separately allocated Rust callback wrapper into the existing private callback cell/trampoline. There is no registry cache, lazy Arc owner, completion-event, worker or unrelated optimization stacked here. The rejected equal-length public registry replacement counterexample remains valid.

The source packet and original planning receipt are retained as authored. Final product-pins.json binds the root-published commit/tree identities and exact manifest/oracle/production/Cargo bodies. Local generation checks existing complete tree objects and the root publication receipts; it does not claim locally fetched commit objects when those objects are absent. CI checks actual HEAD, tree, sole parent, clean checkout, pinned files and the complete source_manifest.py check before and after every semantic arm.

## Execution order and actual scope

The jobs are deliberately sequential for semantics: parent first, then candidate. Parent must actually pass all seven tests and export its frozen wrapper lock plus a SHA-bound successful summary before candidate can start. Candidate consumes the exact lock and resolves with --locked. Only after both semantic jobs succeed can the two normal artifact jobs run in parallel.

The semantic helper creates one small owned external Cargo package, outside the immutable source checkout. The seven local Lua crate paths, production manifests and root lock stay unchanged. Resolver 3 and all seven existing crates.io path patches are explicit in that owned wrapper. omnilua is version 0.7.6 with no defaults plus coroutine/debug, matching the actual service dependency. lua-vm is the same local version 0.7.6. No source crate is copied or edited. The test file is copied byte-for-byte from the frozen source leaf and checked before and after.

Parent seeds the external lock from the frozen root lock, records its single unlocked metadata resolution, and rejects any resulting registry name/version/source/checksum tuple not in that root lock. All local packages must be the seven exact Lua 0.7.6 sources and the new external test root. The resulting wrapper lock is frozen for compilation. Candidate requires byte-equal parent lock, normalized metadata/features and actual compiler producer closure. Missing downloads, resolution failures and lock mismatches are retained and fail the gate.

Each separate runner uses a new target directory. All seven actual first-party library producers and the external test producer must report fresh=false and have captured verbose rustc invocations with the expected source path and O0 profile. This is not an mtime-only freshness claim. One real test ELF per arm is retained as a complete losslessly compressed body, rehashed after execution, with Cargo path/body identity recorded. The exact --list output and execution must report seven passed, zero failed, zero ignored, zero measured and zero filtered tests. An intentional caught panic can appear in stderr; raw stderr is retained.

The exact tests are:

| Shared external oracle | Covered boundary |
| --- | --- |
| nested_coroutine_callbacks_restore_parent_arguments_and_gc_roots | V51 and V54; nested Rust/Lua/coroutine calls, current stack arguments, live coroutine roots and parent restoration |
| error_and_panic_restore_parent_state_with_traceback_capture | Explicit error and unwind conversion, traceback capture and parent state restoration |
| unrooted_callback_releases_capture_once_after_gc | Global-root lifetime and exactly-once capture release by ordinary non-quarantine GC |
| last_function_handle_owns_state_without_a_callback_cycle | Function handles retain their owner and release the final callback capture without an ownership cycle |
| scoped_callback_coroutine_calls_keep_invalidation_and_borrow_rules | Scope invalidation and nested mutable callback refusal |
| userdata_method_callbacks_keep_the_current_coroutine_stack | Userdata method dispatch from coroutine state, argument access and GC |
| retained_public_payload_after_owner_drop_keeps_original_fallback_error | Public raw payload retention after Weak owner death; original trampoline fallback/error and no user callback execution |

Existing normalized runtime manifests list integration-test files absent from this repository. Those names are not test results. The actual runtime crate also has separately retained preexisting cfg(test) fixture issues; this minimal gate does not silently modify those fixtures or count their tests. Root approved the seven external tests per arm for this candidate's narrow correctness gate. This kit does not substitute earlier f1 Arc results, later source heads, or unrelated service suites for these c776 results. Final integration and full TCP/embedded/performance review remain separate required work.

## Compile and ownership contracts

Semantic profile: Rust 1.100.0 commit 0ef1bc386059596dada8fb65b50425aab2ea637a; O0, debug0, 256 codegen units, LTO off, assertions and overflow checks enabled, unwind intact, one build job and incremental compilation off. No CPU specialization or injected Rust flags. Actual Cargo profiles and verbose rustc commands must match. LUA_RS_GC_QUARANTINE is recorded and value 1 is refused; no test is ignored to hide a drop mismatch.

owned.py and cargo_messages.py are byte-identical to the previously reviewed successful gates. evidence.py changes only its experiment schema label. Every Cargo, compiler-version, manifest-check and test stage has a deadline, a single owned process group, raw stdout/stderr, exit status and bounded reap/quiescence proof. Cleanup only signals its unreaped owned group. No new stage follows uncertain cleanup. Failed setup, compile or tests still produce original logs/receipts; uncertain writers permit only a summary archive. The full test ELF is compressed and decompression-verified only after producers stop.

There is no cross-arm target reuse, no cloned full source tree, no new allocator or timing implementation. Only the small successful parent summary/lock/proof crosses semantic jobs. Pair comparison requires 14 real passes, two real ELF bodies, the exact common source, identical dependency/profile contracts and the actual successful parent proof consumed by candidate. Normal jobs must also report success for the overall pair summary to be complete.

## Original normal artifact recipe

The normal helper retains the complete reviewed 25-file Completion/8cc recipe. Its role labels stay parent/native; native maps only to the callback candidate, not a Native-only feature selection. Original ordinary/Lua drivers, Lua scripts, compiler/linking flags, full feature closure, first-party producer freshness, ownership, cleanup and archive rules remain unchanged. It builds one full-default O3 server plus all five original drivers per arm, six real normal ELF bodies each; it does not run products or benchmarks.

Identity substitutions are proved by inverse byte equality for ci-build.py, common.py and engine-ci.yml. build.py additionally restores the already approved one-line execute('fetch-locked', [cargo, 'fetch', '--locked']) before its unchanged offline metadata stage. Removing that one line and reversing identities must recover the reviewed original bytes. Fetch is complete-workspace and locked, without target/feature narrowing, and uses the existing normal owned-stage supervisor. This explicitly preserves the earlier Arc failure: run 48938001377 produced normal ELF 0 and RNG 0 after missing bumpalo at offline metadata; neither that failure nor the corresponding repair changes this production pair or compile profile.

Both normal jobs use source checkout spelling source, checked-in release O3/ThinLTO/debug1/CGU1, jobs1/incremental0, the original full service/core feature union, and no CPU/profile specialization. The copied original five drivers and external legacy helper bodies are SHA-bound. Normal evidence is authoritative for its own actual artifacts; O0 output does not establish normal performance. Adoption still needs matched full TCP and embedded cold/steady Lua plus ordinary controls, correctness/persistence validation and throughput/P99/CPU/RSS review.

## Review and publication

prepare.py only writes the deployment payload, source pins, static inversion proofs, a temporary-index planned helper tree, a small source ZIP and delivery receipt. It never creates a commit or changes a ref. Its planned helper tree is explicitly before a root-owned helper source-manifest refresh. The two product source manifests are already complete and frozen. Preserve all existing failure records and publish only after review; do not claim this source-only package is a completed experiment.
