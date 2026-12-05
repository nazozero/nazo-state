# Reproduce the command order and value lifecycle controls

Production 8c3179143f9427d931bff7b1e2d4f64a2d283e23, PR bddfb7b424e518f522e7e835e9aa3eb632f96068, experimental change b87c9a96d7217786982df74ac4a5a8fb85f7736d. The frozen targets and client build are documented in [271](https://github.com/nazozero/nazo-state/tree/c14ff66ba1d62c54382f92891333e6f706cacf69/research/byte-paths-271) and the [driver](https://github.com/nazozero/nazo-state/tree/6e6a9a76ce88e4f497f742239d7e2564945f22cf/research/byte-collections-270/driver). Native base runs the unchanged generic Store in the same driver as the compared byte store. The TCP baseline is a separate production ELF. The two stages have separate baseline measurements. Exact ELF SHA-256 values are in the two identity files and the per-panel raw receipts. Keep the same toolchain (Rust 1.100.0, Linux x86_64), Cargo.lock, release profiles, allocator and CPU constraints. Changing build directories or linkers may change binary identity.

## Full panels

Use the pinned driver/second Python scripts; retain base-server, prior-server, new-server, prior-abi, new-abi, meter, hot and paced under the names in the identity receipts. Use a separate fresh output directory per host and stage. Install the prior-server and prior-abi as new-server and abi in the accept directory, or the experimental equivalents in the experiment directory. In each include base-server, the common meters and the driver/second scripts. Run once per host per stage, separately from compilation or diagnostic loads:

    sh panel-run.sh gb1
    # second host uses bfk

Each stage has the unfiltered 363-cell absolute and 2,102-row paired tables, raw observations and separate Write/Sync -> reopen controls. The combined ratios in the report are medians of individual pairs. The preexisting gate here considers eligible cells with at least five paired observations and a throughput floor of 0.95. PERSIST performance is reported and excluded from this gate. Fixed-workload short TCP pipeline cells do not qualify for P99 where fewer than 1,000 batch timestamps were available.

## Focused runs

Use a fresh Linux directory for the diagnostic source. Make source/ the clean b87c9a9 checkout and test/ the pinned driver's test/ directory, preserving its relative path dependencies. Put scope.rs, diag.py, epoch.py and delay.py in their parent. On a normal GNU/Linux Rust installation (build.sh and epochbuild.sh show the measured host's private toolchain wiring), run the following sequentially; name each output before the next build mutates the working copy:

    python3 diag.py
    cargo build --locked --release --manifest-path source/Cargo.toml -p nazo-state-server
    cp target/release/nazo-state-server panel/diag-server
    cargo build --locked --release --manifest-path test/driver/Cargo.toml --bin iface
    cp target/release/iface panel/diag-abi
    python3 epoch.py
    cargo build --locked --release --manifest-path test/driver/Cargo.toml --bin iface
    cp target/release/iface panel/epoch-abi
    python3 delay.py
    cargo build --locked --release --manifest-path test/driver/Cargo.toml --bin iface
    cp target/release/iface panel/equal-abi

Set CARGO_TARGET_DIR to the absolute target directory used in those cp commands. Compile repeat.rs (generated from the archived meter.rs with repeat.py) with rustc --edition=2024 -O -o panel/repeat repeat.rs. Distribute the same ELF files to both hosts. From panel/ containing the pinned support scripts and the current study scripts, run each to completion on an otherwise idle test allocation:

    python3 order.py gb1
    python3 carry.py gb1
    python3 phase.py gb1
    python3 identical.py gb1
    python3 epoch-run.py gb1
    python3 confirm-run.py gb1
    python3 fixed.py gb1

Use bfk on the other host. Runs refuse to overwrite their output. The final confirm-run uses a symmetric timer around input allocation/copy, old value verify/drop, sampling 1 in 8 operations. A worker processes its own disjoint keys. “First” means the first replacement of that key in this run. The alternate schedule deliberately withholds half of each worker's keyspace for 4,096 iterations. The preceding epoch-run contains an additional byte-only lock timer; it is retained as a diagnostic and not combined with symmetric stage estimates. Raw order, per-host results, ELF identity, and all negative results are retained. fixed.py uses the same meter on both arms and changes repetitions while keeping the keys fixed. Source and diagnostics run only Nazo-State.

## Replay archived results

    python3 stats.py accept
    python3 stats.py experiment
    for study in order carry phase identical epochs confirm fixed; do python3 pairs.py "$study"; done
    python3 report.py

The CSVs with host, round, seed, arm values and ratios are the quantitative authority. Do not interpret comparisons between independent panels as paired, count categories within one diagnostic process as independent runs, or equate symmetric probe timings with uninstrumented throughput.
