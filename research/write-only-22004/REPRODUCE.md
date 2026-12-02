# Reproduction

Runtime candidate: 960592ad329896634866ee1e3a3258058ad00b1b.
Base: 1be418ac11b1df90e8291968b74f0a56ea16e70f.
Evidence scripts are added in the final evidence commit; runtime/probe unchanged.

Create two clean checkouts (or git archives) at those identities. In each:

```sh
cargo +1.100.0 rustc --example reliability_probe --release --features persistence --locked -- --cfg write_candidate
# Copy target/release/examples/reliability_probe as baseline or candidate.
```

No RUSTFLAGS; root profile and lock unchanged. Both binaries were built on C,
copied byte-for-byte to /root/write-only-measure on A/B/C. Full ELF also retained
locally at D:/self/nazo-phase2-context/write-only-elf, outside Git. Hashes are in
REPORT and every process row. Build paths may change a rebuilt ELF digest; a new
build is a new identity, never relabel it as the archived measured executable.

```sh
python3 run.py a --directory /root/write-only-measure --cpus 246,247,248,249
python3 run.py b --directory /root/write-only-measure --cpus 206,207,208,209
python3 run.py c --directory /root/write-only-measure --cpus 48,49,50,379
```

Use the documented original A/B/C containers (environment receipts retain uname,
affinity, actual quota and filesystem). One panel per host; no tracing/builds on
that host during timing. The runner holds /tmp/nazo-phase2-93.lock. Output files
are create-only. It never excludes or replaces a measurement. Public API probe
is the production example, unchanged. Child wait4 CPU/maxRSS/fault/I/O/context
switch counters are complete process costs; work-window metrics remain distinct.
OS block counters are accounted I/O, not measurements of physical media traffic.

After panels finish, separate instrumentation and boundary controls:

```sh
python3 trace.py /root/write-only-measure --cpu 48
python3 identity.py /root/write-only-measure --checkout /root/write-only-22004
python3 elf.py /root/write-only-measure
python3 boundary.py /root/write-only-22004 /root/write-only-measure/boundary.json
cargo +1.100.0 test --features persistence --lib --locked
```

boundary.py uses the frozen release rlib and a standalone Linux control; no core
patch or injection shim. It handles Rust 1.100's dependency artifact layout by
discovering actual rlib directories. RLIMIT_FSIZE yields actual partial I/O and
EFBIG. These are neither real power loss nor a new general durability proof.
The root unmodified CI workflow supplies the complete required regression/fault
suite; runtime-ci.json and its downloaded fault artifacts preserve that identity.

Copy the 3 *-pairs.jsonl files into evidence, then from the final evidence checkout:

```sh
python3 research/write-only-22004/summarize.py
python3 tools/source_manifest.py check
```

The summarizer requires exactly 184 rows, fixed ELF/driver identities, every pair,
planned rounds, seeds and alternating order. It emits all absolute values,
per-round ratios, ranges and unfavorable observations. P99.9 is unqualified when
the population is below 100000. Baseline/candidate performance must be paired on
the same host, workload, observer mode and round. Raw receipts and historical
counterexamples are never overwritten by new outcomes.
