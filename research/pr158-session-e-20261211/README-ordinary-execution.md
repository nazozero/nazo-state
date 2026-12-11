# Session E: first execution of the ordinary capability study

This is the first execution entry for the previously published, unexecuted
ordinary-storage study `8958b0ca649161e7fce8e1207ffffa98aed9892f`. It does not
repeat the JSON, KNN, Vector, refresh or Field studies.

The product source is frozen to
`ef94acbc0f3a0d877c6518db33ef724d8eb6852d`, tree
`adcdbbdbd9aa36ae2e1d33cf00f6e5be37bd0410`. All three feature closures use this
one commit and the same absolute source directory. The changed public-JSON
dependency edge is present in every arm; no old full build is compared with a
new reduced build.

The earlier `07a1ad5e` product completed the common 44-instance admission gate
and Write/Sync clean-process handoff in run `48772573891`. That source result
is inherited evidence, not certification of the later feature change. The
new product's actual Engine workflow `48786746247` completed successfully
before publication. Both correctness and default ThinLTO release jobs passed;
optimized and native-service jobs were skipped. `ordinary-source-gate.json`
retains the exact source and complete step states. The skipped jobs are not
counted as passes, and no correctness profile is relabeled as performance.

The original `0de7232c` Engine run `48776479220` stopped at the existing TTL
borrow test before the new Search/public-JSON gate. `ef94acbc` changes only
the test's initial fixed observation, retains its real expiry and lock
assertions, and preserves the entire original failed log. It contains no
algorithm change relative to `0de7232c`.

The eight harness files named by `ordinary_study.INPUTS` are byte-identical
to the published source-only study. The workload, toolchain, profiles,
four-pair order, 5-second windows, A/A bounds, stop rule and budgets are
unchanged. This entry changes only the workflow's exact product ref and
adds this provenance note and execution receipt.

The local plan-only check for `ef94acbc` completed with six cases, four
panels and 960 seconds of nominal measurement windows. It validated two
complete independent byte-map cycles, without source resolution, compiler,
product process or performance execution. A first command omitted the
required `--cargo` and `--rustc` arguments and exited at argument parsing;
no output directory or product process was created by that attempt. The
corrected plan used explicit existing executable paths but did not invoke
them.

The runner serially builds full, reduced and core-unified/service-reduced
closures, freezes each executable and dependency closure, then executes
the original bounded schedule. Actual Cargo JSON must prove the features
and release profile. Native full/union is retained as a natural control,
not presumed to improve. TCP server and client CPU/memory remain separately
reported as well as combined. An A/A failure preserves all observations
and stops the remaining study; it does not trigger an automatic rerun or
permit a threshold change.

This workload covers ordinary Memory GET and changed-value SET/GET through
Native, EmbeddedCommands and one-client P1 TCP. It does not measure invoked
JSON/Search capability performance, saturation, durable writes, crash
recovery or cross-node operations. Results must retain that scope.

## First execution failure and narrow continuation

Run `48790843961` (research `535561d8584b2826aa0dd11d90524d4b0b785e1b`)
failed before any product operation, preflight or timed sample. The full
product Cargo build exited zero. Linking the standalone Native driver then
reported E0432 because it imported `Native` from the crate root. The actual
public type is `nazo_state::native::Native`; the root exports `ByteStore` and
the public `native` module, but does not re-export this type.

The continuation changes only that import in the eight executable harness
inputs. Their other seven files, the driver body, product SHA, generated
plans, toolchain, feature closures, profiles, pair order, measurement windows,
thresholds and budgets are unchanged. This repairs an observed harness
compilation error; it is not a rerun of a failed A/A result. No A/A or A/B
samples existed in the first run.

`ordinary-link-failure-v1/` preserves all 88 non-ELF artifact members exactly,
the complete job log, metadata and a manifest of all 89 original members.
The never-executed 79,567,144-byte server ELF is represented by its original
byte count and SHA256; its bytes and the ZIP container are not in this small
source evidence package. The original artifact remains identified by its
GitHub artifact ID and complete ZIP SHA256. No performance result is inferred
from the successful product build or from the unexecuted executable.
