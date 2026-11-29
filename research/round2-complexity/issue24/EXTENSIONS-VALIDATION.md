# Second-stage verification plan

## Completed execution — read evidence on recovery

The source freeze was published at
`d0cb1cee6681e01f514675144830251485543613` (C17). The single declared run
passed all six commands, including four new Rust tests with nine old tests
filtered out and both new mathematical checkers. The result is preserved in
`evidence/extensions.json` and interpreted in `EXTENSIONS-RESULTS.md`.
The commands and prospective language below are the historical pre-run plan,
not a pending instruction to repeat successful checks.

## Original source-freeze plan

Research date: 2026-11-29, Asia/Shanghai. This is a new source freeze after
C16 `98b754b71b2f4b9fa478ea56052f30a8b81b4c95`. The source and this plan must
be published before the commands below execute. At source-freeze publication,
no result of these new checks is asserted. The actual source SHA is recorded
in Issues #24/#19 and later in the evidence file.

## Exactly what is new

| Check | Declared scope |
| --- | --- |
| Periodic Rust module | Four new tests only, selected by `periodic::`; the nine C15 tests must be reported as filtered out |
| Exhaustive periodic states | 34,880 binary state/background instances for q=1,2,3, every divisor d, all binary alpha,beta and every single-coordinate flip of either raw factor |
| Periodic word histories | Six fixed (q,d) pairs, 2,048 steps each, with mixed equal/unequal paired and ordinary updates; direct raw-array oracle |
| Background/cancellation discriminator | 10,000 equal-pair steps with no defects; isolated ordinary defects and exact cancellation; two ordinary-carry counterexamples |
| Partition migration | All GF(2) set partitions at n=1..4 and all two-row target matrices, plus fixed GF(3)/GF(5) weighted instances and periodic specializations; direct enumeration of raw-read subsets versus the equal-column formula |
| Higher frames | Nine (dimension, side, prime) matrix instances: dimensions/sides (2,3), (2,4), (3,3) over F2,F3,F5; exact ranks, distinct directions, boundary identity, all translations and support bounds |
| Canonical-path repair | 343 route/amplitude cases at side lengths 3,4,7 over F2,F3,F5, enumerating every gauge constant in the explicit face frame |

Rust formatting and warnings-denied Clippy include the whole witness crate
because the new public module must compile with its existing modules. The
driver verifies the exact compiler identity, all compiled source files and
both new Python checkers against the published HEAD. It does not execute the
three C15 mathematical checkers or the historical 228-case experiment.

An independent static review found that the higher-frame checker's initial
polynomial test potentials became a constant and zero over GF(2), producing
zero boundary/coboundary updates. Before any execution they were replaced by
non-gauge potentials with explicit nonzero checks. This was a coverage repair
found in review, not an unreported failed run. The general rank proof never
depended on those potentials.

## One declared execution

After publishing and checking out the source freeze, run once:

```sh
RUSTUP_HOME=/workspace/scratch/2e9d55551e95/toolchain/rustup \
CARGO_HOME=/workspace/scratch/2e9d55551e95/toolchain/cargo \
python3 research/round2-complexity/issue24/scripts/run_extensions.py \
  --cargo /workspace/scratch/2e9d55551e95/toolchain/cargo/bin/cargo
```

The dependency-free witness remains safe Rust **1.100.0 / Edition 2024**.
The driver exclusively creates `evidence/extensions.json`, atomically saves
each step, records full source SHA256 values and commands, and imposes a
60-second limit on each command. Timeout terminates only the process group
created for that command and preserves partial output. Failure stops the
run; a source correction requires a new published checkpoint and a new
evidence filename. Neither a timeout nor a failed finite instance implies
a universal impossibility theorem.

The Python source remains standard-library-only. Its matrices and arithmetic
are exact. Test timing printed by Cargo is incidental execution provenance,
not a benchmark. Hardware isolation, PMU admission, native-key transactions,
concurrent publication and synchronous durability are outside this witness.

## Interpretation and recovery

The finite checks corroborate the parameterized proofs and implementation;
they do not establish those proofs by enumeration. A successful result must
be separately committed and reviewed. Once that evidence exists, recovery
reads it instead of rerunning a successful matrix. New theoretical files
on coefficient changes or equality in the one-write bound are separate from
the tested Rust implementation and must not be described as executed code.

The research remains ACTIVE after this check. The next decisions concern
future-visible coefficient changes, necessary redundancy in dynamic
encodings, and jointly charging aggregate and defect migration.
