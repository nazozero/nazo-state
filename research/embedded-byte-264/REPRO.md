# Replay and identities

The production baseline is 0bd2e79c5c4376a3ddba90d82eaff6a37ab2d875. The ByteStore runtime is e9014fa88f1d8e40b26f3feff3a2ce10acd9f574 and the final tests are pinned at ddb52da3814b92d1617e8f9971d450d221bd16f6. CI identities are in ci-before.json. Cargo.lock belongs to the engine. The benchmark has its own lock inside spill-driver.tgz. Rust 1.100.0 x86_64 Linux, system glibc, release/ThinLTO/one codegen unit. All binary digests refer to the actual original runs. A rebuild has its own identity.

## Recalculate without executing engines

Extract the per-host receipt archives into an empty copy of the evidence directory. Unpack the drivers archive there. Run the following with Python 3.

```sh
for h in gb1 bfk; do
  tar xf "$h-fixed.tgz"
  tar xf "$h-default.tgz"
  mkdir -p "product/$h"
  tar xf "$h-product.tgz" -C "product/$h"
  tar xf "$h-compat.tgz"
  tar xf "$h-service-compat.tgz"
done
tar xf drivers.tgz
for panel in qualified deployed; do
  python3 analyze.py "$panel"
  python3 analyze.py "$panel-writes"
  python3 score.py "$panel"
done
python3 report264.py
python3 compat-report.py
python3 service-report.py
cp results.py product/results.py
python3 product/results.py
python3 verify_product.py
```

## Rebuild and replay

Run in an empty directory. Obtain the Git tree of the SHA above and use git archive to create base.tgz from the production parent. Add the pinned ByteStore runtime files from the final candidate to qualified-src.tgz (`src/byte_memory`, `src/lib.rs`, `tests/byte_memory.rs`). Extract drivers.tgz. Set env.sh to select the stated Rust toolchain, linker, and an absolute CARGO_TARGET_DIR under the empty directory. The archived measured run also used an isolated RUSTUP_HOME and CARGO_HOME. Fixed-shard baseline source is frozen-source.tar.gz. Run frozen-build.sh, build the original lifecycle.rs and churn.rs in the same old workspace (examples named lifecycle264 and churn264), and copy the executables to out/old-life and out/old-churn. Use formal.sh and panel.sh for the new source. Execute exactly once per fresh working directory per panel. Host labels gb1 and bfk determine the balanced ordering. Defaults.sh builds the two default adapters and runs the first host. Copy and verify the matching ELFs, then use deployed.py bfk deployed read and deployed.py bfk deployed writes. File permissions must be executable on Linux, including both old control binaries.

identity.sh builds the old public generic consumers and the actual Linux server before and after importing the runtime change at the same canonical path; it records .text digests. compat.py uses the identical generic adapter and dedicated balanced seeds. The native product drivers in all-src.tgz and the TCP drivers in drivers.tgz are the versioned harnesses from the prior production panel. suite-build.sh relinks the native consumers and server against this candidate. suite-run.sh uses the sealed third-party executables (see product-elf.sha and the prior benchmark-261 archive for identities), verifies peer and client hashes, then runs embedded, standard TCP, large-object, recovery, offered-load and supplementary cases. All services bind loopback and use fresh temporary data directories. The external suite uses the archived locked competition harness from spill-driver.tgz (the standalone historical all-src.tgz contains an incomplete lock). Use one timed job at a time per container. A shared CPU quota and load on the underlying machine remain sources of variation. In the defaults panel, copying and unpacking the separately archived deployment suite overlapped part of the measurements. No rounds removed.

PSS and RSS in the ByteStore interface panel are complete process snapshots after preload. Blank metrics mean the observer did not collect them. Benchmarks with batch or API latency have different time boundaries; tail percentiles from fewer than 100,000 events are descriptive. Source and tests for the previous alternatives are outside the adopted runtime; the compact screen summaries retain adverse measurements. Source identities and SHA256SUMS permit replay without committing executable objects to git.
