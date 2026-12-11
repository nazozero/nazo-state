# Session C: consuming RESP3 span ownership mechanism gate

This is an experimental source study based on product `3226f1cd42d45da09893312179d9f5096c01143a` (tree `34deb721fd539a0c54bb236e97d85bad09725465`), compared with the complete original codec at parent `3207c15d75d926846fde6d3e368d4de81a4dca3d`. Neither experimental variant is a published product or covered by the base product's successful CI. Preparation has not compiled or executed either variant. An actual Actions receipt, when available, is the execution evidence.

The previous independent spans Vec candidate is preserved at 3226. Its completed mechanism gate found higher requested-byte peaks in 28 of 44 paired paths. This study tests whether safe consuming collection can reuse the already allocated argument Frame Vec, and whether returning a compact span Vec avoids transferring that larger capacity into the ready command. No previous results are rewritten or pooled with new observations.

## Sources and semantic boundary

`variants/shrunk/resp_codec.rs` is the candidate for review. `variants/unshrunk/resp_codec.rs` is a mechanism control. Both files are complete modules; their exact hashes and minimal patches are in `variants.json`. Only the three normalization functions differ from 3226. The encoder and scan/decode/build implementation remain complete and unchanged.

Both variants fully decode first, remove top-level attributes, check array and argument count, emit the array header, then process arguments left to right with the original attribute stripping and encoder. The public `normalize_request` API retains its signature and plain loop, with no span Vec. The service-only path consumes the argument Vec through `map(...).collect::<Result<Vec<_>, _>>()`; shrunk additionally calls `shrink_to_fit` after successful collection. Error propagation still drops the output and remaining arguments. Neither implementation uses new unsafe code or changes Args, pipeline, command identity, connection state or storage.

Rust 1.100 consuming collection may reuse storage when the iterator and type layouts satisfy its specialization. That is a hypothesis checked by independent observed sizes, alignments and capacities, not an assumed guarantee from argument count. The destination capacity may represent the source's entire larger allocation. Explicit or implicit shrinking can call the allocator; the new explicit shrink adds an OOM boundary. Equal pointers do not establish absence of copying, allocator-internal overlap or allocator work.

## One isolated job

The dedicated workflow builds the real `nazo-state` core library once from unchanged base product source, using Rust/Cargo 1.100.0 and all eight explicit features: fixed-clock, json, key-watch, persistence, probabilistic, search, timeseries and vector. It uses a fresh target directory with O0, debug information disabled, incremental disabled, configured LTO false and 128 codegen units. Cargo JSON must prove the exact features, a fresh build, O0, debug information level 0, enabled debug assertions and a non-test library. LTO/codegen-units/incremental are recorded configured environment values; this gate does not record verbose Cargo rustc invocations. Core build duration is not performance evidence.

Cargo 1.100 can put library artifacts under `target/.../build/<crate>/<hash>/out`. The runner collects actual library filenames from every Cargo compiler-artifact event, checks they reside under the new target directory, then copies the recorded artifacts into a frozen dependency directory. Same-name collisions require identical hashes. The core `--extern` names the exact Cargo rlib, and every source/copy hash and rustc argument is retained. The runner does not guess a conventional `deps` directory and never substitutes primitives or stubs.

The runner uses the complete published first gate helpers in `inherited_gate.py` without calling its main entry point. `run_reuse.py` owns this study's stricter registry guard, source preparation, two variants and exit policy. Shrunk executes first, followed by unshrunk within the shared 960-second execution budget. The workflow timeout is 20 minutes; the core build is separately bounded at 720 seconds. A final 30-second allowance can verify source identity only, never extend builds, tests or probes. Insufficient shared budget is a failed study.

Each variant links the same real core and compiles all five complete public modules with the complete original codec. The module test binary uses O0/debug0/LTO-off/CGU128. Its list must contain exactly 26 unique tests including all five frozen cross-source tests, and each test runs separately by exact name. This includes full wire and Args comparison, fragmented requests, pipeline suffixes, type/error precedence, limits, reset, rollback and caller-constructed frames.

## Separate observations

The original `frozen-cross-v2` directory contains twelve unchanged files verified against `frozen-manifest.json`. In particular `mechanism_probe.rs`, `cross_source_tests.rs`, `harness.rs` and `analyze_ledger.py` are byte-identical to the previous gate. Each experimental variant links the original 22-case probe unchanged at O3/debug0/LTO-off/CGU128 and emits 264 rows: 22 cases, two feed paths, parent/candidate, and after-normalize/ready/released stages. Both variants retain their parent rows. These repeated controls are not independent statistical samples; 528 rows is a bookkeeping total, not a larger workload universe.

A separate layout executable uses the same case geometry and adds only safe size/alignment/capacity/address observations to a copy of the source. It has no counting allocator. Its 44 records include input Frame length/capacity, collected span length/capacity, final span capacity and both wire capacities. The analyzer cross-checks `wire_capacity + span_capacity * size_of(span)` with the original uninstrumented probe's ready-live bytes. This is a cross-executable capacity proof, not a claim that the instrumented executable measures the same live scope. Full instrumentation differences and extracted-section hashes are retained.

A separate error/drop executable retains the original probe's entire allocator/lifecycle prefix and adds only three valid RESP3 inputs that fail the argument-type contract at the first, middle or last argument. Each contains owned attribute metadata and chunk vectors, with complete and 37-byte feeds. Its 36 rows per variant (72 separate total) check matching error text/meaning, zero ready and released live bytes, exact object/byte balances, and early-drop ownership. These rows are not inserted into the original 22-case ledger. Error ready-live must be zero for each arm as well as equal between arms.

Only the dedicated mechanism/error processes install the request counting allocator. Every binary's complete source, build arguments and identity are retained. No server/TCP build, traffic, timing, throughput, P99, CPU or memory-residency experiment runs here.

## Preregistered exit policy

- Exit 1, `failed`: either required variant fails construction, an exact test, execution or analysis; a source/dependency identity changes; or the shared budget is insufficient. Every available stdout/stderr, command receipt and failure is retained. Both variants are attempted while budget remains.
- Exit 2, `completed_counterexample`: both variants complete, and shrunk has any positive requested-byte peak, ready-live or allocator-call delta in the original or separate error pairs.
- Exit 0, `completed_mechanism_gate`: both variants complete with no such positive shrunk delta. This does not adopt the product or prove service performance.

Positive unshrunk deltas are diagnostic and do not decide shrunk's outcome or short-circuit either variant. A semantic or construction failure of the control makes the required study incomplete; it is not silently excused. Raw observations are preserved regardless of classification. `adoption` and `performance_claim` remain false.

Requested allocation-layout peaks do not measure RSS, allocator usable sizes, internal realloc overlap/copying or OOM behavior. Shrink might look acceptable in this mechanism ledger and still fail a later broader memory or service gate. Eliminating a parse alone is not evidence of a net benefit.

## Registration and artifacts

The source manifest must preserve all 2,415 old file entries and every non-file metadata field exactly. The only permitted additions are this exact research directory and its one dedicated workflow. The current manifest must equal every actual tracked/new nonignored file of any extension. The git diff must be exactly those additions plus the registry itself. The guard checks all actual hashes before and after; it does not waive research files or a general documentation directory.

The uploaded output contains the entire executed study harness, exact current and base registry bytes, dedicated workflow, complete original/base/variant/instrumented source snapshots, source-before/after records, compiler/dependency inventories, full commands, exact test list/logs, all raw JSONL and analyses, and any failures. Executable, rlib and dependency bodies live outside the upload; their hashes and original locations are retained. The source manifest registers every new helper, JSON file, patch, README and workflow, not only Rust files.

The initial local workspace disappeared while preparation was under review. Published frozen files were restored through exact GitHub source retrieval and verified against their original manifest. Both experimental codec hashes match the previously reviewed copies exactly. Unpublished orchestration/helpers were restored and are subject to fresh static review. Restoration itself did not rerun any research.
