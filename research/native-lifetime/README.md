# Native ownership, publication and projected lifetime support

Fifth-round continuation of [Issue #33](https://github.com/nazozero/nazo-state/issues/33).
Frozen parent: `f0c662d9da699985c03b158c7d0ae39c21e8d9f7`.
Independent branch: `research/33-native-lifetime-round5`.
Rust **1.100.0**, Edition **2024**. No main merge.

The parent already established restricted Release-prefix publication, physical
support selection and a paid lock/Arc native bridge. Its completed measurements
are not rerun. This round studies the missing acquisition-to-reclamation path
with immutable native non-Clone values, exact keys and changing layouts.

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
