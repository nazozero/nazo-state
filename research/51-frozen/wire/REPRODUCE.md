# Reproduce the service acceptance panels

Each campaign starts in a new empty output directory. Do not reuse attempt IDs. All ratios are ce961375 divided by the reference in the same mode, pass, workload, and round. The explicit order in each preregistration precedes all measurements. Read-only commands against a Sync backend do not issue timed writes. These are closed-loop measurements with no independent producer and no client FIFO admission process. RTT is from immediately before the full send through receipt and validation of its full expected response. Reactor, syscall, network, storage and engine timestamps inside this interval are unavailable. No physical scheduling or device attribution follows from its duration.

Exact inputs are in environment.json, inputs.sha256, inputs-W2.sha256, inputs-W3.sha256 and latency-inputs.sha256. W1 reproduces F's binary pair exactly. The static d7277dd6 control was built from the same compiled service/core Rust code as fc14d56a. Its nondefault journal-study feature and tool bin add Cargo input differences. W2 and W3 use an actual build of fc14d56a, identified in the linked F admission report. Read-only passes use the two retained service.py modules from the frozen references below. The closest rebuild of any historical ELF can differ in paths or build IDs; publish actual hashes for every new execution.

    git worktree add --detach candidate ce9613752e4dcde5eaca050302e612e53300a7e2
    git worktree add --detach direct fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746
    git worktree add --detach static d7277dd69e06aa0a63a5c1ddb7aa4e4d6e60fd6a
    git worktree add --detach bounded 34b21e22ab81428acd158a8cb513801427c473c4
    (cd candidate && python3 tools/source_manifest.py check && cargo +1.100.0 build --workspace --release --locked)
    (cd direct/research/75-service && cargo +1.100.0 build --release --locked --bin nazo-service-research)
    (cd static/research/75-service && cargo +1.100.0 build --release --locked --bin nazo-service-research)
    (cd candidate && python3 acceptance/build_references.py --output /absolute/empty/references)

The four run-*.sh files contain the actual commands with the paths, CPU pinning and exposed lock used here. To relocate a reproduction, substitute the absolute paths to the rebuilt artifacts and the driver/harness. Keep raw output and experiment IDs separate from this campaign. Source for small_panel.py and service.py lives in bounded/research/42-bounded-atomic-read/service; server_harness.py in static/research/75-service. Set TMPDIR to a fresh directory on the tested filesystem, e.g. ext4, before starting Python. Executable commands for the archived environment:

    bash run-capacity.sh
    bash run-latency.sh
    bash run-write.sh
    bash run-write.sh /absolute/empty/references/reference-build.json
    bash run-reads.sh /absolute/empty/references/reference-build.json
    python3 audit.py capacity
    python3 audit.py latency
    python3 audit.py internal
    python3 audit.py external
    python3 audit.py reads

For each phase the audit derives per-process numerical inputs and ratio vectors, including every outlying repetition, and serial RTT ranks directly from lossless compressed little-endian u64 samples in actual request order. Metrics in tables are medians of paired ratios. Full JSON files also include separate per-arm units and medians/ranges; one cannot reconstruct a paired median by dividing independent medians. Cumulative per-process VmHWM is an RSS high-water mark. Per-case RSS/PSS observations are instantaneous points; peak PSS was unobserved. Client-side histogram handling near a /proc sampling point can affect resident client memory. Short-memory windows count successful ACKs, not device durability. Individual SET and mixed runs match work, single-key returned bytes, and completion. The W2 Sync depth-1 contract verifies each successful ACK before the next command and checks the full final value of all keys after clean reopen. Consult any ACK-crash receipt separately. W2 counts generation/preencoding outside the capacity window, includes it in the labelled lifecycle, and records callback and user/system process CPU through shutdown. Benchmark client, observer and compiler versions are all part of the result's scope.

The W3 preregistration's phrase "32 startup/shutdown clocks" was a drafting error. The driver records one spawn-to-ready interval and one complete lifecycle per actual arm process group. There are 96 primary groups across the complete W3 campaign. The timing origin precedes temporary directory initialization; spawn-to-ready additionally includes CONFIG reads and executable hashing when those occur. All clocks and all process counts remain visible in the raw rows.

W2's even number of alternating updates returns the final bits to the initial bits. The separate, untimed W2-REOPEN-NOTE.md control uses full distinguishable pre/post values for each key at clean restart. Its raw four-engine receipt is reopen-distinct.jsonl. Neither those 32 full values per arm nor a successful clean reopen establish ACK-crash or physical power-loss guarantees.
