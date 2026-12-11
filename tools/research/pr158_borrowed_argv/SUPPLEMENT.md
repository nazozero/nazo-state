# Native argument oracle supplement

This branch repairs one shared test and leaves every reviewed product blob
unchanged. It does not retry the original complete gate or claim performance
acceptance. Source identities are in `supplement-pair.json`; the original frozen
gate and its `pair.json` remain available as provenance.

## Existing evidence and its limits

Run [48837719100](https://github.com/nazozero/nazo-state/actions/runs/48837719100)
finished all four full/minimal × O0/O3 jobs. Its 82 real Rust exact-test processes
produced **74 passes and 8 failures**. All eight failures are the same shared
`inline_and_typed_requests_preserve_negotiated_protocol_semantics` oracle,
original index 8, on both arms. The gate also passed all **24 public TCP
diagnostics cases** over RESP2/3 × Memory/Write/Sync in its full configurations.
No selected Rust tests were blocked or left unexecuted. The immutable failed run
and four original artifacts are retained.

An independent audit checked ZIP sizes, SHA256, CRC, all 454 archived members,
actual rustc commands and Cargo features/profiles, exact process argv/exits and
raw test summaries, original public protocol receipts and observations. The
artifact manifest also lists 16 empty runtime `.lock` files that the artifact
uploader omitted because they were hidden. This is recorded explicitly in
`inherited-evidence.json`; those missing files are not relabelled as archived.
ELF bytes are not duplicated in these small test artifacts. The original gate
measured their identity and the audit links that identity to actual executions.

The 12 original layout observations consistently show 64-bit `Args` and its
iterator at 32 B, while **`Option<Args>` grows from 32 B to 40 B**. This is a
representation/stack-layout cost. It is not an assertion about a public FFI ABI.
The earlier iterator-consumption failure in run 48831472188 is separately
documented in `rejected_oracle.json`; it remains rejected and unmodified.

## What is repaired

The original shared oracle wrongly expected RESP3 simple-string command
arguments to succeed. Native `normalize_request` deliberately accepts only
Bulk/Chunked arguments after removing attributes. Both protocols must reject
simple-string command names/arguments. A normal Bulk request succeeds in both;
the existing codec oracle's attributed, streamed array with a chunked binary
argument succeeds through the public RESP3 request path and fails under RESP2.
The original inline, binary, empty-value and multiple-request/no-partial-write
assertions remain in this exact test.

Only that last test function and the generated source manifest differ between
each new source arm and its corresponding previous arm. The candidate's product
files and direct borrowed-constructor tests remain identical Git blobs. The
supplement verifies these facts before compiling, along with the source parent
chain, complete source manifest, shared oracle/configuration blobs and the actual
compiled test roster. No absent constructor is fabricated on the parent arm.

## Exactly what runs now

`run_supplement.py` builds the actual unit-test executable in each of the four
original configurations, records actual rustc/Cargo flags, features and ELF
identity, and runs **only original exact-8 once on each arm: eight processes**.
It does not run the other 74 passing tests, create protocol servers or remeasure
layout. The original full gate's verified assertions and observations are
inherited, with explicit source-identity checks and artifact references.

Each arm's failure is saved before the next independent arm starts. A build
failure marks that arm's test blocked, not passed. Every actual process has its
original stdout, stderr and exit receipt; final failure remains nonzero. There
are no retries. Python controls use only tiny fixtures to check this collection
behavior, zero/ignored-test rejection and invalid same-product inheritance.

A successful supplement establishes repaired shared-oracle correctness together
with the inherited evidence. **Neither original failed run is reported as fully
passing**, and the supplement itself does not report 82 newly passing tests.
Both O0 and O3/LTO-off/CGU128 remain correctness configurations. Default
ThinLTO/CGU1 full-feature embedded/TCP throughput, CPU, P99 and memory experiments
are still required before adopting this candidate. Enum tag cost, lost iterator
specialization and `Option` size growth remain explicit counterexamples.
