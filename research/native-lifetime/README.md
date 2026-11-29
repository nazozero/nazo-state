# Native ownership, publication and projected lifetime support

Fifth-round continuation of [Issue #33](https://github.com/nazozero/nazo-state/issues/33).
Frozen parent: `f0c662d9da699985c03b158c7d0ae39c21e8d9f7`.
Independent branch: `research/33-native-lifetime-round5`.
Rust **1.100.0**, Edition **2024**. No main merge.

The parent already established restricted Release-prefix publication, physical
support selection and a paid lock/Arc native bridge. Its completed measurements
are not rerun. This round studies the missing acquisition-to-reclamation path
with immutable native non-Clone values, exact keys and changing layouts.

## Completed C1–C4 results and recovery

Start with the [Chinese report](REPORT.zh_CN.md) and the **latest** section at
[RESUME.md](RESUME.md). The later historical sections preserve the original
hypotheses and failed measurements; they are not the current task list.

C4 combines exact deletion evidence with unique native destruction ownership.
It removes the separate birth-owner inventory and collector Owner HashMap.
The native API preserves full snapshots, exact point borrows, conditional
multi-key commits, dynamic keys/layouts, lazy expiry and delayed owning return.
Successful writers still contend on one root CAS, and each proposal rebuilds
O(N) flat metadata. No concurrent Q or synchronous durable engine is claimed.

All six feature configurations passed native tests under Rust1.100.0:17 tests
for each tracing order,23 for each indexed-edge order,27 for each ownership-
partition order. The latter includes independent Drop-unwind and owned-return
checks. Six actual release executables passed synchronization/payload-load
inspection before C4's108 fixed-count and180 concurrent processes.

There is a scoped full-path win at64 keys with3 readers/4 conflicting writers:
Partition completes362.518k writes/s (three-round median), tracing286.418k and
indexed Edge261.004k. At1,024 keys the same comparison reverses:48.434k versus
50.695k and50.343k. Constant-hash old-Root retention also remains a strong
negative case. The report includes all conditions, ranges, tails and cleanup;
collector savings alone are never presented as total-path savings.

| Stage | Frozen implementation | Data / arithmetic evidence |
| --- | --- | --- |
| C1 native predecessor cut | `eaf4386f2fa3b5464b5caf9ff39373c3ba1d147b` | [C1 audit](sources/C1_MEASUREMENT_AUDIT.md); byte-exact data repaired at `fe55efb4384404f890d3439da1e720752330c47c` |
| C2 Release narrowing / owning return | `3735ee5edc9f3f38eb509809f3f60a2baf134159` | [C2 audit](sources/C2_MEASUREMENT_AUDIT.md), [follow-up](results/followup/) |
| C3 deletion-edge support | `952fc56362fba0abbf2261f271c47c6ad1fcaac6` | [C3 audit](sources/C3_MEASUREMENT_AUDIT.md), completed evidence `2f45a3f22003fd6fa243f56f8f9c26b051a80bfc` |
| C4 direct ownership partition | `d48efac4d9cd8680fefe8e925ee2285ef158db4e` | [C4 audit](sources/C4_MEASUREMENT_AUDIT.md), data checkpoint `2551d66e1635c1d422e3e094dbc27f86b23fd82d` |

The C3 concurrent run HEAD was666b5077a90808df71d96b3d487ede3555fbac27;
its22 bound files equal C3's implementation freeze. C4 fixed/concurrent HEADs
were788f2c587357c3a50db4fd7ca2322d5f4e1a2538 and60ead124fec55976731a45b2a0e3c65244dca29c;
all25 bound files equal the C4 freeze. Later documentation/audits do not change
which code was measured. Preserved executable artifacts are local-only; their
exact hashes and compiler version are in each receipt. The original generic
C1 `bench` and C2 `lifecycle` paths were later rebuilt; those old executable
bytes are no longer present there. Their frozen source, data, machine-code
receipts and completed measurement-time audits remain preserved. C2 named
bench copies, C3 named copies and all six C4 named copies are still available.

## Proof and implementation map

| Obligation | Primary artifact | Independent review |
| --- | --- | --- |
| Native acquisition / predecessor cut / support | [LIFETIME_CUTS](theory/LIFETIME_CUTS.md) | [C1](theory/INDEPENDENT_REVIEW.md) |
| Same-slot Release narrowing | [RELEASE_NARROWING](theory/RELEASE_NARROWING.md) | [C2](theory/C2_REVIEW.md) |
| Delayed owned-value return | [OWNERSHIP_RETURN](theory/OWNERSHIP_RETURN.md) | [return tests](prototype/tests/return_review.rs) |
| One-shot exact deletion edges | [EDGE_SUPPORT](theory/EDGE_SUPPORT.md) | [C3](theory/EDGE_REVIEW.md) |
| Unique ownership without birth index | [OWNERSHIP_PARTITION](theory/OWNERSHIP_PARTITION.md) | [C4](theory/PARTITION_REVIEW.md) |
| Dynamic Q / transaction / durability boundary | [COMPATIBILITY](theory/COMPATIBILITY.md) | [published-Q review](theory/EDGE_REVIEW.md#9-bounded-compatibility-note-for-qs-published-r2) |

The [Rust prototype](prototype/src/lib.rs) is standalone, not linked into the
production crate. `edge-ownership` implies `edge-support`; add
`release-narrowing` for the measured release-exit variant. Default tracing and
all-SC controls are retained. No per-native Arc, registry lock or finite
generation field is used in the candidate path; fixed registration, scans,
allocation, exact death metadata and final destruction still cost work.

## Reproduction boundaries

Completed campaigns need not be rerun to restore this checkpoint. Read their
receipts and audits first. For a new independent verification, run from the
repository root:

```sh
PATH=/home/agent/.cargo/bin:$PATH python3 research/native-lifetime/scripts/verify_c4.py
python3 research/native-lifetime/scripts/audit_partition.py
```

The auditor checks preserved local binaries and the frozen source commits.
It is not a build or a new timing campaign. A different machine must rebuild
and record its own binary identity; reproducible source does not imply a
byte-identical executable at different absolute build paths. Full campaign
commands and original budgets are preserved inRESUME andEXPERIMENTS. Always
choose a new output directory. Current `run_edge.py` and `run_followup.py`
refuse an existing receipt; the historical `run_campaign.py` and
`run_lifecycle.py` do not provide that overwrite guard. Do not rerun their old
commands against the preserved result paths.

## Initial research questions

1. Can a native borrow protect the exact support it exposes, after a safe
   transition from protecting the full layout used to discover that support?
2. Can ownership follow changes of reachable support rather than per-object
   reader reference counts, without keeping all intervening versions alive?
3. Under what conditions can conflicting writers prepare in parallel and
   publish by one root CAS while retaining unchanged native allocations?
4. Which publication, protection and recovery information is genuinely shared,
   and which only appears shared in a scalar or immutable-layout model?

Hazard-pointer acquisition, RCU, interval reclamation, immutable snapshots,
pointer tagging, tracing and CAS are prior art, not inventions of this round.
Any new claim must be about an explicitly proved representation/transition
property and must survive comparison to that prior art. A failed performance
prototype is evidence about a cost, not automatic rejection of the mathematics.

See `RESUME.md` for the active checkpoint and `EXPERIMENTS.md` for the measurement
contract. Proofs, finite models, actual Rust tests and hardware measurements are
separate evidence levels. Research remains open.
