# Healthy Lua Task scope: precise regression control and correction

This is a source-only gate kit for the independent scope correction on `9208a473f10795ac6298f92698366687f83a1f9e`. It has run no compiler, product, unit test or benchmark. It must be frozen to actual root-published common/fixed source commit IDs before CI can run. The normative identities are in product-pins.json; source-review contains the immutable preparation and full production/oracle review.

The Source-prelude repair in 9208 retains its accepted-first-Task protection but inadvertently holds the healthy Task's Waiters Arc, Delivery and partially moved Task tail across the next receiver wait. The candidate adds an inner task scope and a shadow Task move, restoring their original end-of-command destruction boundary. No cache, worker laziness, dispatch policy or performance candidate is stacked here.

## Five actual executions in each arm

The parent runs first. Its new test must produce one exact direct ownership assertion failure after a real healthy EVAL response, Permit retirement, deterministic boundary observation and controlled cleanup. Its original four work tests must all pass. Only then may the fixed arm run: all five must pass, and the healthy worker must retire by actual sender destruction and the real next receive, not by a forced test exit.

The test order is:

1. `healthy_task_releases_runtime_delivery_and_task_tails_before_the_next_receive`
2. `panicking_worker_disconnects_before_releasing_its_claim`
3. `failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions`
4. `failed_dispatch_keeps_reactor_connections_alive`
5. `accepted_task_is_retired_when_source_panics_before_entering_its_view`

Each is fully qualified with `script::work::tests::`. Their common test source is byte-identical. The previous four-test file remains an exact 15,973-byte prefix. The actual ELF's filtered list must expose exactly these five names, and each test executes separately with `--exact --nocapture --test-threads=1`. Planned counts are ten actual executions, nine passes and one retained parent failure. No failed parent test is reported as a pass.

The target assertion is pinned to work_tests.rs:598:5 and message `healthy task owners must retire before the next receive`. The parent must report left `(2, 2, 4)`, right `(1, 1, 2)`, exit 101, one announced/failed test, and the exact target in libtest's failure list. The parser requires its real test-thread panic header, normalized source path, line, column, equality-assertion type, message and both values. An unrelated panic with a matching annotation is rejected.

The target must additionally report all three source-bound observations. Parent: boundary owners `(2,2,4)`, owners after external drop `(1,1,2)`, terminal Source owners 1 and runtime/completion/wake owners 0, natural shutdown false and forced test loop exit true. Fixed: boundary `(1,1,2)`, owners after external drop `(0,0,0)`, same terminal owner counts, natural shutdown true and forced test loop exit false. Both markers also require the verified real response and retired Permit. The controlled parent cleanup exists solely to avoid keeping its proven cycle alive after recording the negative; it cannot satisfy the fixed arm's natural retirement condition.

Every watchdog is an infrastructure error. A timeout, unexpected tuple, wrong panic site, missing event, signal, zero tests, failed cleanup or different failure is not accepted as the control reproduction. Any such result remains a failing gate with its actual output preserved.

For this healthy target only, all standard Rust thread panic headers in stdout and stderr are retained: the parent must emit exactly its one precise target assertion header, and the fixed arm must emit none. An additional worker-thread panic cannot be hidden by otherwise valid libtest output or terminal markers. The pair report independently checks these counts and retains the headers. The four original tests keep their original intentional-panic contracts.

## Original fresh full-default O0 contract

The execution mechanism is inherited from reviewed and published helper `0e42906bad75aca1360a2542842ed8a5ec7e8c88`. owned.py and cargo_messages.py are exact bytes. Evidence changes schema names only. Actual Cargo and rustc contract functions, bounded subprocess cleanup, complete ELF retention and source checks remain unchanged. The original stricter panic parser is reused; only the bound target identities and recorded resource-state checks change.

Each arm has a distinct brand-new target, with no correctness cache:

```text
cargo +1.100.0 test --locked -p nazo-state-server --lib --no-run --message-format=json-render-diagnostics -vv
```

The exact full-default service/core feature sets remain frozen. Dev/test O0, debug0, CGU256, LTO off, assertions and overflow checks on, panic unwind, jobs1 and incremental0 are correctness-only settings. Ambient Rust target/profile/flag injection is removed. All repository-local producers must actually report fresh=false. Actual core/server rustc --cfg feature lists, source arguments and profile options must match the corresponding Cargo producers and the fixed feature closure.

The actual owned test executable must have ELF magic and a complete lossless gzip body, verified by decompressed size/hash and rehashed after testing. The actual source commit/tree/sole parent, selected source SHA256/Git blobs, complete manifest, clean status, compiler/Cargo identity, registry checksums, helper files and test roster are captured and checked. Paired actual dependency closures and common oracle bytes must agree.

Every stage has a bounded owner, captured exit, waited process group and absence proof. Raw logs and executable bodies are inspected/archived only after all owned writers are quiescent. Setup, format, compilation, test and timeout failures remain archived as failures. The pair job runs even after a failed arm and writes a refusal rather than inventing missing evidence.

No normal product, driver, performance panel or unrelated feature matrix is run by this helper. The older four-test gate and its positive results are not rewritten; this separate test covers the missed healthy-to-idle ownership boundary. Source success is not claimed before the actual gate, and O0 correctness is not a performance result.

## Publication and review

The proposed branch is `research/pr158-lua-worker-task-scope-r1-gates`. Ordinary CI only adds an exclusion for this exact research push branch; all other events/jobs stay unchanged. Root publishes the exact source leaves, then freeze.py verifies their actual local Git commit/sole-parent/tree/all pinned source bodies and updates workflow/helper pins. Root must freeze the complete helper manifest and publish it before any run.

source-index.json and preparation-receipt.json distinguish the pre-freeze draft from actual frozen identities. No root checkout/index/ref is modified by kit preparation. No new PR or merge is involved. The independent lazy-worker draft remains paused until this correction passes.
