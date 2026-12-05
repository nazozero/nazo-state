# Reproduce the Nazo-only comparison

Use Rust 1.100.0, release profile, Cargo.lock and Linux x86_64. Source refs:

| Role | Git object |
|---|---|
| main, private Memory service and typed embedded baseline | 8c3179143f9427d931bff7b1e2d4f64a2d283e23 |
| previous PR head, copying embedded GETDEL | 84464408005910d3518c603ed60df07e69f3c306 |
| compact footer experiment | 1bf2d3bf7b5d071a6ae03093c70069dca0510e2b |
| identical footer runtime, corrected README checksum | 8c32bc891b4b5f9dd479c336be743baeca39c70a |
| boxed keyed rows and indirect deadline handles | 9a5b77714bff024a258f013904bec06115f7c67a |
| exact deadline in wide boxed rows | 52dedf66f1ad43a6433174c88cd7a0807c4a51f4 |

The common workload source is research/command-panel-267/driver at main. The two-round driver, entire prespecified third round, boundary, footprint, hot and offered-load adapters, toolchain provisioning and archived earlier ELF hashes are under research/byte-default-268 at 525579b7cb627a1ec94995ca54145946e3526240. This evidence branch adds driver/adapt.py to use the owned get, set and take API for byte results. Neither server nor the network client switches the RESP semantics. All builds use the same compiler, build location, ThinLTO profile, locked dependencies and system allocator. The native comparison runs both store types from one candidate interface executable per revision. The extra old120 arm uses the previously frozen driver binary. ELF hash receipts record each actual build, including relinks.

On two clean Linux directories install the pinned compiler and C linker or use the previous bootstrap.sh. Export CARGO_TARGET_DIR, CC and CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER as in the previous build.sh. For each revision archive the exact ref to the filename used by the corresponding build script. Build the main service and candidate, then build the benchmark driver under test/driver with its dependency set to ../../source. Apply driver/adapt.py to a fresh copy of the stock adapter. Compile meter, hot and paced from the command-panel-267 driver or verify the saved binaries by SHA. Use the same binaries on the two hosts.

For the main panel each host's directory holds base-server, new-server, abi, abi-old, old120-server, hot, paced, meter, common261.py, grid.py, hot.py, open.py, panel.py, extra.py, confirm.py, footprint.py, boundary.py, and driver/run.sh and focal.py from this evidence directory. Label hosts gb1 and bfk. In an unused output directory run:

```sh
sh run.sh "$HOST"
python3 focal.py "$HOST"
cp offered.jsonl "$HOST-offer.jsonl"
```

The supplemental 4-arm PERSIST control uses a fresh instance per arm. Apply driver/ablate2.py to the 9a5b777 source in source/, build the server, call it indirect-expiry-server, then run driver/persist.py. This diagnostic restores location → value/expiry lookup → expiry assignment with the same record layout. The 3-arm gate uses 9a5b777 as handles and 52dedf6 as direct. Run driver/gate.py with the matching abi-direct and direct-server, before the final full panel. In these scripts samples with different operation counts, arrival schedules or API contracts keep their own cells.

For geometry, extract the chosen archive in source/, apply the corresponding geo.py old, geo2.py new or geo3.py new and run:

```sh
for w in 31 64 81; do WIDTH=$w cargo test --locked --release -p nazo-state --manifest-path source/Cargo.toml --lib measure_geometry_269 -- --nocapture; done
```

Only diagnostic binaries contain the geometry test. The diagnostic reads the real table length, advertised capacity, item width and slab payload sizes. For the newly filled tables the 7/8 growth rule converts the advertised capacity to physical bucket count. The computed bytes exclude control blocks, headers, allocator rounding and non-table memory. PSS comes from a separate uninstrumented service after loading and validating the full million-key population.

All original samples are archived. raw/ belongs to the final candidate; handles/raw/ and intermediate/raw/ retain the earlier revisions. Run `python3 stats.py .` in this evidence directory to regenerate the main absolute and paired CSVs. Repeat for handles and intermediate by passing the subdirectory. In the supplied CSVs, base and new are separately computed absolute medians. The ratio column takes the median of per-host, per-round ratios. Missing tails indicate insufficient samples, including short destructive runs. Checksums are relative to the evidence directory.
