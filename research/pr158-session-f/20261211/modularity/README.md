# Session F — inactive distributed capability cost, both attempts

The two attempts use the same frozen study
`c952d6644c62ab1b317c27859aa894448fc99dc4` and the same product
`b266f875110e982443b9a03512973e52739253b2`. The only product variable is
compile-time service Replication/Cluster/Sentinel and core Replication.
Both arms retain the other original full local capabilities and run standalone.

## Results must remain separate

| Original execution | Actual outcome | Independent evidence review |
| --- | --- | --- |
| 48788762120 attempt1 | 48 AA cells; MIX50/C4 batch P99 paired median 1.324063625 exceeds the fixed 1.15 bound; zero AB | 4,889 checks; full original ZIP preserved |
| Same run, predeclared single attempt2 | 48 AA and 48 AB cells; four AA case medians pass original bounds | 12,201 checks; full original ZIP preserved |

The one independent retry was declared in PR comment 7621944909 before its
execution. The first failure is not overwritten or corrected by the second
attempt. No observations are removed, no AA subtraction is performed, and no
further retry is used to select a passing result.

Attempt2 reduced/full six-pair median ratios:

| Case | Throughput | Service CPU/command | Whole P16 batch P99 | PSS |
| --- | ---: | ---: | ---: | ---: |
| GET C1 | 1.034579 | 0.965689 | 0.985017 | 0.906658 |
| GET C4 | 1.095516 | 0.913211 | 0.916237 | 0.977549 |
| MIX50 C1 | 1.060539 | 0.953863 | 0.930462 | 0.908090 |
| MIX50 C4 | 1.094282 | 0.914688 | 0.913708 | 0.904143 |

These medians do not erase adverse pairs. GET C1 P99 rises 2.509523x and
4.511522x in two pairs, with opposite arm order; its throughput is lower in
two of six pairs. MIX50 C4 has a 1.615884x P99 pair. GET C4 RSS/PSS are higher
in three pairs. Seven individual AA metric pairs exceed the median-gate bounds.
All raw signs and magnitudes are retained under attempt-2.

## Evidence and interpretation

The native preservation workflow downloads each original artifact by its
frozen numeric ID directly into `attempt-N/raw/original.zip`, verifies its
complete byte length, SHA-256 and all member CRCs, then reruns the unchanged
read-only audit against the two pinned Git trees. It also downloads each
original job log directly to `attempt-N/raw/original-job.log`. The two server
executables and shared wire executable remain inside each untouched original
ZIP. No archive is reconstructed, extracted into a source checkout, repacked,
or transferred through model context.

`native-preservation-plan.json` freezes the exact inputs. A successful native
Git publication contains the two complete ZIPs and a dated receipt directory
under `native-preservation/`. Until that workflow has succeeded and its commit
has been verified, this branch contains preparation and inherited text audits;
it does not claim that the original ZIPs have already been saved here.
Historical `attempt1-preservation.json` and `publication-files.json` remain
unchanged as prior receipts. Current membership is the source manifest and
native preservation receipt, not their superseded staging layout.

The original uploader's omitted dependency binaries remain recorded as
omitted; their receipts are not presented as rehashed absent bytes.

The scope is Native Memory standalone TCP, P16/32-byte values/64 keys per
client/C1 or C4, the fixed non-ThinLTO research build and its constrained runner.
It does not show the cost in A's integrated feature graph, Embedded or Sync,
active replication, real Cluster throughput, or main-to-final-PR nonregression.
Service-only CPU is the historical protocol; client CPU and total network
bytes were not measured. Future complete replication work measures both ends.

Actual Cargo JSON proves each feature set and O3/debug0/test=false artifacts.
The nonverbose production build log does not independently retain the full
rustc invocation for requested LTO-off/CGU128. The initial attempt1 wording
is retained unchanged; use this explicit attribution limit with both attempts.

Together the observations support measurable inactive distributed-capability
cost in this restricted source/runner setting. They do not prove universal
Pareto optimality, consistently lower resident memory or stable tail latency.
