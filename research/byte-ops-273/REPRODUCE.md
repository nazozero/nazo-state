# Reproduction and decision boundary

Repository main 8c3179143f9427d931bff7b1e2d4f64a2d283e23. Reviewed PR #120 bddfb7b424e518f522e7e835e9aa3eb632f96068. Final engineering eec10ec212e63b21adc2c62f3b54334d9009580c. Cargo.lock, rust-toolchain.toml and the two native/driver release profiles are frozen. Only Nazo-State is exercised. There is no separate-person audit. Production merge requires the established throughput floor for every eligible cell, plus correctness, GETDEL and resident-space checks. Common cells have 3 pairs per host. A ratio is computed per host/seed/round before taking the median; absolute columns are separate medians. PERSIST throughput is recorded and excluded from the floor by owner decision.

## Sources and build

Use the pinned [273 predecessor](https://github.com/nazozero/nazo-state/tree/a9226e40373327acf69ce5ac1021e05585483adb/research/byte-order-272), [source and panel build](https://github.com/nazozero/nazo-state/tree/c14ff66ba1d62c54382f92891333e6f706cacf69/research/byte-paths-271), and [native driver and full command panel](https://github.com/nazozero/nazo-state/tree/6e6a9a76ce88e4f497f742239d7e2564945f22cf/research/byte-collections-270/driver). Default release profile, ThinLTO, one codegen unit, Linux x86_64, system glibc allocator, Rust 1.100.0. The generic native comparison uses the production Store implementation instantiated for a 16-byte array key in the same uninstrumented driver ELF as the candidate. The TCP production reference is the real 8c31791 server. The entire end-to-end input allocation, old-value check, and destruction are included. Network load generation runs on four CPUs separate from four available to the service in the multi-core panels. Native callers use the pinned topology-based assignment. The hosts are shared and not qualified for hardware-event attribution.

For each entry in identity.json, check out that source under source/ and copy the pinned driver's test/ directory next to it. Set CARGO_TARGET_DIR to an independent absolute directory before running:

    cargo +1.100.0 build --release --locked --manifest-path source/Cargo.toml -p nazo-state-server
    cargo +1.100.0 build --release --locked --manifest-path test/driver/Cargo.toml --bin iface
    cargo +1.100.0 test --workspace --all-features --release --locked --manifest-path source/Cargo.toml

Name the first executable new-server and the second abi. Each stage used one binary build distributed to both hosts. The reference base-server and meter/hot/paced identities are in every raw/*-elf.sha. Rebuilding with a different sysroot or source path can change SHA. Verifier verify.py checks the Git archive bytes against the production source manifest, all public ELF receipts against the actual transported binary archive, the number of paired correctness successes, separate recovery steps, and Linux workspace success. The source archives and ELF transport packages stay out of the Git research branch. Archive sources from the Git commits with git archive --format=tar.gz. The old seventh source 7ab61eb was superseded before building by eec10ec, changing only a test lint and the corresponding file manifest. The source archive received by the build host was independently hashed. The exact test source is eec10ec.

For the before/after layout causal control, packed-abi and packed-server denote stage six, whose Shard placed the deadline summary before the lock and used natural Table alignment. abi and new-server denote the reverted layout. Only a test lint and the layout differ between those source trees. The unmodified native client source is used in both comparison ELFs. The same-build ownership control is a separate binary; add ownership.rs as a bin in the pinned driver manifest without changing its dependencies. For the additional deadline API comparison copy api-adapter.py next to the test/ tree, keep an unmodified iface binary, apply the patch and rebuild iface as api-abi. It adds separately labelled modes only in the supplementary control. These are never used for the original full-panel merge gate.

## Measurements

Copy driver/second/*.py from the pinned driver revision, the corresponding baseline, candidate and client ELFs, plus the scripts in this receipt. Use fresh directories since output files are opened with exclusive creation. With Linux execute permissions applied and no build or other study running in the allocation:

    sh panel-run.sh gb1
    python3 focus.py gb1
    python3 isolate.py gb1
    python3 api.py gb1
    python3 tcp-aa.py gb1

Use bfk on the other host. Run only the controls applicable to the chosen build. In isolate.py each seed balances three arms across the two hosts. control.py runs the initial embedded API A/A and ownership controls for stage three. For the complete null panel, null.sh installs the exact same production server as both aliases and rewrites only the two embedded driver labels to nazo, leaving pairs, schedule, seeds, checks and all 16 commands unchanged. A/A output remains separate from the adoption sample. Raw row timestamps and CPU/latency reporting use the original driver contract and encoded sample thresholds. Individual short TCP cells may omit P99/P99.9.

Initial startup mistakes were stopped and preserved separately from completed rows. The first bfk unpack omitted the execute bit on archived reference ELFs; its initial server startup failed. The first layout-control launch omitted the required affinity argument and emitted zero rows on either host. Both were corrected before running complete balanced data. In the separate null panel the original native reference ELF also lacked its execute bit. All 1,512 launch failures are retained under null/admission. Only those two embedded sections were rerun after correcting the mode. All successful TCP observations were retained exactly as recorded. An additional Windows all-feature workspace run encountered Unix-only service / directory-sync restrictions. Windows core byte-focused tests succeeded. Linux workspace tests and pinned GitHub CI are the adoption controls. The first CI on b138d49 stopped on a test lint; the final candidate uses is_multiple_of and its CI is recorded separately.

## Replay the included raw evidence

    for stage in first second third fourth fifth sixth seventh null; do python3 stats.py "$stage"; done
    for study in focus focus2 focus3 focus4 focus5 focus6 control api api7 placement netcheck; do python3 pairs.py "$study"; done
    python3 make-report.py

The full-panel data are gzipped individual observations shared by stage. Each pairs.csv retains all paired absolutes, and absolute.csv includes per-cell paired ratios/available tail samples, CPU and memory. below-gate.csv lists all unfavorable eligible cells, including the unchanged production A/A panel flagged as null. REPRODUCE.md and the SHA list describe this evidence branch; they are not part of the engineering code SHA.
