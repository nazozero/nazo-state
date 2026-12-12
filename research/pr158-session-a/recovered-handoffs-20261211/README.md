# Session A: recovered B / E / G handoffs, 2026-12-11

This is source recovery after the executor reset near 08:49 UTC, not production
adoption or a completed performance comparison. The publication base is
`3207c15d75d926846fde6d3e368d4de81a4dca3d`. Its product files equal the
previous `fb0fb86` base. Every patch here applies independently to that base;
no product source is changed by this research checkpoint.

| Owner | Recovered input | Historical candidate | Remaining work |
| --- | --- | --- | --- |
| B | `list-single-read-9ef5dbc.patch`, `list_read_alloc.rs` | `9ef5dbc3b5de15a2e9950b5c7bfa2c8816c41523` | Complete current-source correctness and full-feature Native / EmbeddedCommands / TCP comparisons. |
| E | `search-refresh-366d55.patch` | `366d55cb507a7c9cb336c586106126bf3a215440` | Module and service verification, actual code size and end-to-end performance. |
| G, with F reviewing Cluster semantics | `timeseries-topology-predicate-1d837.patch` | `1d837547a0ed74e63ba8abc89088c517a49832fa` | Restore relevant concurrency tests and execute actual product tests / performance controls. |

The old local commit objects are not promised as fetchable remote objects.
These files provide a new recoverable input under the Session A branch. The
original test additions for the list and topology parent/candidate pairs could
not be recovered; no new file pretends to be those original tests.

## Preserved semantic boundaries

The list patch only removes unnecessary containers for one selected element.
It retains empty-range traversal, skipped-record validation, selected-record
validation before the callback, callback failures and the original native read
scope. The reconstructed list postimage matches the historical abbreviated Git
blob identity `1b71b6b` from the captured diff. B can combine its subsequent ring
skip research only after validating those same traversal/error boundaries.

The Search patch retains snapshot acquisition, the original single time sample
and the empty-shard return. Its non-generic helper owns the existing temporary
maps and sets; it introduces one direct call on changed-shard refreshes, with no
additional per-row dynamic dispatch. That call and code-layout changes are
costs to measure. E owns further module work; A reviews shared engine boundaries.

The topology predicate must retain the original Source-to-Cluster mutex scope.
An earlier draft released Source first and could combine an old Automatic
selection with a later Cluster state that never coexisted. The corrected match
keeps the guard until the predicate returns. When integrating optional Cluster,
put feature handling inside the Automatic arm; do not disable explicit topology.

## What survived, and what did not

The probe was restored from captured complete formatted source displays; the
Search diff was independently restored twice with identical bytes. Original
probe source hashes were not captured, so the new hashes are recovery identities,
not a claimed comparison to a surviving old Git object. `README.addition.md` is
the original standalone probe usage addition, not the complete old harness.

`historical-records.recovered.json` distinguishes the subagent's source/link
observations from later root observations. Before the reset, the root observed
list tests 7/7 on both old sources, Search core tests 49/49 on `366d55`, and one
successful candidate allocation-probe process. The complete old logs, compiler
artifacts and probe output rows did not survive. No parent allocation probe was
completed. No allocation reduction or timing benefit is asserted here.

The 24-cell identical-binary full-core-union A/A control failed calibration:
paired throughput differed by +6.605%, -8.496% and -15.486% for GET, first-element
LINDEX and last-element LINDEX. These recovered aggregate observations are not
a reconstructed raw dataset, a noise correction or performance acceptance.

`search-static-symbols.recovered-subset.json` belongs to historical `61a2ff7`
ci-release, not a new fb0 build. Its 18 refresh bodies totaling 484,788 bytes
describe existing repeated code, not candidate savings. The original full
symbol/manifest files and ELF are unavailable. Fresh acceptance must retain
its actual source, build flags, features, binary identity and adverse results.

The fully preserved fixture change is separately published as `3207c15d`, with
its original failed CI record and controlled positive/negative WATCH evidence.
That evidence is not affected by the loss of these unpushed research artifacts.
