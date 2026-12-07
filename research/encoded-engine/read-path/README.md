# Additional byte lookup experiments

The control is the encoded candidate with eight-byte little-endian word hashing
and exact eight-byte comparisons. We tested two independent changes against
this same control. Both use the existing physical table. Neither was adopted.

* `fixed-read.patch` recognizes an existing B24 bank whose keys are all eight
  bytes. It checks the complete header before taking a fixed eight-byte value
  slice. Finite deadlines and other value lengths use the ordinary entry reader.
* `compact-first.patch` skips the preliminary heap occupancy check and probes
  the compact bank first for short keys. The heap probe remains on a miss.

The six alternated rounds ran fresh processes with CPU affinity 7. The workload
is the sibling `embedded.rs` driver. Cardinalities are 1,048,576 for typed
integers, 131,072 for raw64/mixed, 65,536 for TTL and 256 for 512 KiB values.
The typed hit phase reads eight million values, with one timing sample in 256.
Process CPU includes setup, reads and teardown. CPU results cannot be
attributed to an individual phase. Each arm uses independently randomized
per-store hash seeds. These local process comparisons include CPU scheduling
and memory-system noise.

| Variant | Typed hit wall time, paired median | Faster rounds | Typed whole-process CPU, paired median | Raw 64-byte hit wall time |
|---|---:|---:|---:|---:|
| Identical binary A/A | 0.992× | 3/6 | 0.835× | 1.034× |
| Fixed B24 read | 1.337× | 1/6 | 1.372× | 0.907× |
| Compact bank first | 1.008× | 2/6 | 1.018× | 1.055× |

Ratios are variant/control. All phases and P95/P99/P99.9 samples remain in the
three CSV files. A/A was discovered when Cargo reused an example artifact for
same-named packages in a shared target directory. We verified binary identity
before classifying it as a noise control. We used distinct package identities
for the actual alternatives and checked their executable hashes. The fixed-read
arm regressed on the targeted workload. Compact-first did not establish a
benefit. The A/A spread limits finer-grained conclusions.

The exact pre-experiment source SHA-256 values were
`8dd3f83ee45369792d7fac779c355d0f4d56d1646b98f49fc2bc7a641f578248` for
`src/byte_memory/table.rs`,
`f5e53044ccd74c0656d7d64587bc2cfe9edc8083f45ff8e5e5fb5b2b9a2c74b7` for
`src/byte_memory/table/compact.rs` and
`bf3d143ab3a843258fe8b6a08d7caee00033efe7496fd77650e7fd95db5881a0` for
`src/byte_memory/mod.rs`. The executable SHA-256 values were
`458bc0612c7a1be5fdfafc2292fcda34f2fc11267c860cc2dff45d9e1d3192b1`
(control), `8c009a1de196b1bf535d22f2ec868d8639446477f8a0f93ef80c8b86665577a0`
(fixed read), and `48352fe711e492611bef32daa58b44e143a0f8dbbfa82851d89ea4d469cb7a34`
(compact first).

For replay, apply each patch separately in a disposable checkout of the byte
candidate. Run the compiler specified by the root manifest, set
`CARGO_PROFILE_RELEASE_DEBUG=0` and use a **separate target directory for each
checkout**. Build the unmodified `../embedded.rs` driver as a release example
against each checkout. Run it with the mode and cardinality listed above,
alternating base/variant order across rounds. On the same three builds,
`hit-boundaries.rs` also passed as an integration test. It covers varied
lengths, exact eight-byte keys, prefix aliases and elapsed/finite deadlines.

## Row width and layout history

A third independent experiment (`narrow.patch`) adds a 20-byte row bank for
up to 16 combined key/value bytes. It starts each shard in this bank. The
existing 24-byte and larger alternatives, one index per compact bank and
16-resident-row widening threshold were retained. Six alternating pairs used
the same CPU affinity and optimized compiler. The uniform benchmark is the
same million-integer harness as above. In the boundary experiment
(`boundary.rs`), the first 65,536 keys have 8-byte values and the remaining
983,040 have 12-byte values. Keys are always eight bytes.

| Shape | Paired median put wall time | Hit wall time | PSS, control → narrow | Paired median PSS ratio |
|---|---:|---:|---:|---:|
| Uniform 8/8 | 0.617× | 1.244× | 57,557 → 47,853 KiB | 0.830× |
| 8/8 followed by 8/12 | 2.249× | 2.535× | 57,255 → 168,238 KiB | 2.938× |

The existing widening limit means that late 20-byte payloads spill after the
new smaller bank has filled. The boundary workload regressed on time and
memory in all six pairs. The experiment is rejected. Absolute raw observations
are retained in `narrow.csv`. Benchmark executable SHA-256 values are
`fb1fb7210a4e5ff77fbd48ad2f60da801881cadda5e58893bfacaa7bf07e7d86`
(uniform narrow), `c6a61ad1dd1f9cdd941d508597f99f9de61514e9d6dcf692d4d1946ea50cf49f`
(boundary control), and
`5a7a005bd87a391acb44799caf2091cb24b698bab1b4ff7ae110411c3ecdc681`
(boundary narrow).

## Incremental cost of a typed read on one physical table

`codec-cost.rs` compares a typed u64/u64 read to a direct raw read doing the
same explicit little-endian conversion. Each process warms both paths on the
same data, pages, shard routes and hash seed, then alternates six pairs. Three
fresh processes per cardinality ran on CPU 6. At 8,192 resident keys each arm
runs 1,048,576 reads, while at 1,048,576 keys it runs 4,194,304.

| Resident keys | Median typed/raw wall time across 18 pairs | Per-process medians |
|---:|---:|---|
| 8,192 | 1.026× | 1.064×, 1.020×, 1.024× |
| 1,048,576 | 0.988× | 0.981×, 1.004×, 0.962× |

The million-key result gives no evidence that the typed forwarding and scalar
decode explain the larger difference to the historical native table. At 8K
the small overhead was directional in 17/18 pairs. This measures warm scalar
reads only. Serde records, borrowed text validation, and host boundary copies
have separate costs. All per-pair measurements are in `codec-access.csv`.

The one-process pilot (`codec-access-pilot.csv`) used only 32,768 reads at 8K.
The six 8K pairs showed appreciable run-to-run variation, which motivated the
longer phases and extra processes above. The pilot clock measured the same
4,194,304 reads per arm at one million resident keys.
