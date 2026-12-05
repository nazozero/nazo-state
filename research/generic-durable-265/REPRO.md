# Reproduce the comparison

Use a 64-bit Linux host, Rust 1.100.0, Edition 2024, system glibc, the pinned engine and benchmark dependency locks. The benchmark calls the generic DurableStore/WriteStore openers and official kevy-embedded 7.0.0. The CPU allowlists, cgroup and ELF hashes are recorded separately for gb1 and bfk. The two phases used the same host assignments and did not run two performance panels concurrently on one host. The primary workload measures 128 preload inserts, then 2,048 timed independent overwrites across four callers; its write stopwatch starts after preload and includes the required final barrier. The open stopwatch excludes preparation and the subsequent equality oracle. The hot case repeatedly overwrites the same key with the same bytes. Version-stamped histories of concurrent writes to that key are outside this control.

## Recalculate the tables

In a copy of the evidence directory extract raw.tgz and drivers.tgz. For each of product and product-first, unpack gb1.tgz into its gb1 directory and bfk.tgz into bfk, copy results.py into that product directory, then run it. Python 3 and the standard library suffice.

```sh
for panel in confirm final accepted owner; do python3 tables.py "$panel"; done
python3 reduced.py
python3 reduced.py -final
python3 scoreowner.py
python3 qualify.py
python3 report265.py
```

The labels in the frozen scripts identify executions. `confirm` is the rejected opportunistic second-wave scheduler; `final` is the first recovery-only run before the archive-lock change; `accepted` refers to the final submitted source's benchmark run. The word in that filename does not imply a passed gate. The two fully measured source heads are distinct. elf-receipt.json records the exact SHA and segment signatures.

## Rebuild and execute

Check out production 18a9161ee3bc104279f9ed3b6cdd809527bd4675 and the two production candidates d5aaf17e3e776ca73e37f802ee7a3ea7937e3a79 and 62086c5d475a9378c476b932f24469b5a2a1051b in separate copies. Use the same canonical build path between arms. Unpack all-src.tgz into test/driver, set the nazo-state path dependency in its Cargo.toml to ../base, and place the selected checkout at test/base. Use native.Cargo.lock for production, benchmark.Cargo.lock for recovery builds. The drivers' own release profile and final binary hashes are in the receipts. Rebuilding at a different path creates a different identity.

```sh
cargo +1.100.0 test --manifest-path test/base/Cargo.toml --locked --workspace --all-features --release
cargo +1.100.0 build --release --locked --manifest-path test/driver/Cargo.toml --bins
cargo +1.100.0 build --release --locked --manifest-path test/base/Cargo.toml -p nazo-state-server
```

Copy the baseline generic binary to arms/base and the candidate to arms/new. Both competitors are selectable in the same generic driver. Run `python3 panel.py gb1 accepted` on the first host and `python3 panel.py bfk accepted` on the second. Each round has a fresh data directory. Run only once per fresh results directory. For the same-file check copy cross.rs and replay265.rs into each checkout's examples, build with persistence enabled and place baseline and candidate binaries under full as in finalbuild.sh. Run `python3 cross.py gb1` or bfk. The corresponding resulting files in the second phase have the suffix -final. The original cross probe, dir disposition, and failure controls are indexed in raw.tgz.

For the causal control, compile probe.c with cc -shared -fPIC -pthread and place it in probe.so. Place the frozen #116 generic executable in baseline/generic. Run `python3 cause.py gb1` or bfk with a fresh workspace. The mutex arm serializes real synchronization and includes mutex overhead. Run physfix.py for the six two-method physical controls. The attempted RWF_DSYNC Python control lacked a binding, so no conclusion is drawn about kernel support. The intentionally failing lock regression is constructed by `python3 fixlock.py <production-copy> before` and executed with the single test filter archive_lock_ends_with_checkpoint_ownership. At final SHA the test is already present and must pass. Do not apply the generation script to the final commit. The test-only two-wave controls in audit-wave.sh use a separate isolated checkout of the rejected prototype.

Product drivers are the same ones used for #116. Retrieve the pinned service distributions and meters from its benchmark setup; common261.py and environment/identity receipts identify the ELFs. Each host runs native261.py, tcp261.py, extended.py, open.py and supp.py in sequence. Run block.py from that host's extracted suite directory for the paired historical SETEX and 512 KiB controls. No system under test is installed as a persistent service. Supplied tar archives contain source or compact receipts; generated executables are represented by their hashes.
