# Scientific result ledger: concurrency, expiry, lifecycle and dependency certificates

This ledger classifies mathematical statements separately from code experiments, novelty and complete-engine readiness. The root manifest gives exact commits. Source references below are repository-relative within the named frozen track.

## Accepted within explicit premises

| ID | Result | Evidence independently inspected | Scope / value |
|---|---|---|---|
| LC-A1 | Ordered full-footprint reservation plus SC nonreused generations gives linearizable fixed-scalar updates and accepted double-collect snapshots | #2 `kernel/src/lib.rs`, `kernel/src/split.rs`, `kernel-review.md` | Finite scalar model. Aborted reservations may restore the same word but do not change abstract state. This distinction is necessary for the proof. Known ingredients; no generic ownership result. |
| LC-A2 | An active arbitrary borrow prevents safe owned transfer/destruction of that same non-Clone value until the borrower is excluded or finishes | #2 `theory.md`, baseline `src/store.rs`, linked #6 | A semantic ownership constraint, not a requirement for one specific lock/RMW mechanism. Session registration can amortize but must be charged. |
| LC-A3 | Stable-before-publication is stronger than durable acknowledgment or a numerically ordered commit position | #2 `baseline-audit.md`, `claim-review.md`, linked #7, baseline `before_publish` call sites | Recovery must contain the complete atomic effect and required evidence before external observation. A durable frontier cannot substitute for bytes/records. |
| LC-A4 | Complete active-slot assignment coverage permits a safe historical-minimum lower bound without rereading all current deadlines | #4 `COVERAGE_MODEL.md`, `deadline-lab/src/lib.rs` (`Layout::Covered`, `collect_covered`) | External serialization, exact active/seen identities, all assignments included in historical min. Early transient assignments may poison the bound conservatively. |
| LC-A5 | Count-only old-horizon evidence admits a zero-output query requiring all W record probes | #4 `HORIZON_LIMIT.md` | Only the declared count evidence, arbitrary consistent deadlines, no richer summaries/layout/history. Exact minimum is a valid counterexample to a generic small-summary lower bound. |
| LC-A6 | Monotone extension preserves an early lower certificate; shortening below the certificate requires evidence maintenance | #4 `DEADLINE_MODEL.md`, #5 `model.md`, #17 `THEORY.md` and code | Sequential or correctly synchronized publication. It says nothing about free final repair or all renewal distributions. |
| LC-A7 | Shared lifetime metadata is equivalent to member materialization if the allowed future updates preserve the declared common lease | #5 `factorization.md`, `cohort.rs`, `singleton.rs` | Current equality alone is insufficient. Fixed memberships and no rebinding are essential to removing captured-generation fields. |
| LC-A8 | Staged tree repair can preserve conservative bounds through historical gate witnesses, even when a gate's numeric minimum is unchanged | #17 `THEORY.md`, `models/REPAIR_REVIEW.md`, `prototype/src/tree.rs` | SC control and leaf/gate exclusion. Parent numerical values alone do not give the proof. Gates on an unchanged path are a real cost. |
| LC-A9 | Dirty inbox coverage requires installed, dirty, or captured-pending evidence; original per-phase dirty/root work satisfies D+R<=N | #17 `THEORY.md`, `prototype/src/inbox.rs`, `models/PHASE_REVIEW.md` | Fixed slots/cutoff, sole heap owner, per-leaf clear lock, captured key installed before next heap decision. It is not a global snapshot. |
| LC-A10 | Adaptive dense refresh has N+T inspection bound and linear local rebuild work | #17 `ADAPTIVE_REVIEW.md`, `prototype/src/inbox.rs` | It does not inherit D+R<=N: reinsertion can make a prefix-inspected slot be removed again during full refresh. Lock wait/Drop time excluded from instruction count. |
| LC-A11 | Preserving a finite phase inventory gives a finite own-step bound; current minimum selection alone does not imply fairness | #17 `models/PHASE_REVIEW.md`, `FAIRNESS_REVIEW.md`, saved lasso outputs | W+2N+1 microsteps when repair and install are split; fixed domain and cutoff. Per-call budget must not reset the residual inventory. |
| LC-A12 | Static complete-graph SSN/ESSN sufficient certificates are acyclic; ESSN accepts a superset of SSN in the stated graph model | #17 `models/TRANSACTION_CERTIFICATES_REVIEW.md`, graph scripts/results | Backward closure is essential. Sufficient, not complete, DAG test. No concurrent protocol, opacity or FnOnce proof. |
| LC-A13 | A captured identity inventory can bound logical consumption, if complete inventory and atomic resolution are given | #17 `models/DYNAMIC_DIRECTORY_AUTHOR.md` and critique | Those are nontrivial hypotheses, not implemented O(1) primitives. Fixed physical addresses alone do not provide the inventory. |

## Refuted claims / retained counterexamples

| ID | Precisely rejected statement | Reason and source | What survives |
|---|---|---|---|
| LC-R1 | Release/acquire double collect alone supplies portable global snapshot order | #2 IRIW yields accepted (1,0) and (0,1) from independent writers, requiring a serialization cycle | SC restricted kernel and possible separately proved weaker-order protocols |
| LC-R2 | Pointer equality or two equal collects suffice for prepared-old-value OCC | #2 descriptor-decision counterexample and T1->T2->T3->T1 read-dependency cycle | Proper reservations/validation, known descriptor protocols, new staged protocols with proofs |
| LC-R3 | Reaching TTL implies safe physical reclamation | Borrow at time 9, expiry 10, resume dereference 11 (#5 model; #2 ownership) | TTL may stop new acquisitions; lifetime evidence remains separate |
| LC-R4 | One common total event order and one prefix cutoff exactly express independent lifecycle predicates | #5 two incomparable commit/expiry cuts | Product order, tuple encoding, conservative filters, genuine cohort factorization |
| LC-R5 | A value-only CAS upward repair detects every concurrent earlier insertion | Global bound remains 3 while writer inserts deadline 5; repair CAS 3->100 succeeds (#12) | Versions, gates, exact dirty inventories or another complete transition witness |
| LC-R6 | Coverage completion alone implies a sufficiently late minimum | Assign A=1, A=100, B=100: full coverage but historical minimum 1 (#4) | Restricted no-early-assignment read-elimination lemma |
| LC-R7 | Conservative spatial certificates are output-sensitive in actual expired record count only | Renew one minimum per occupied leaf: full resident scanning with zero expirations (#4/#5) | A bound including stale certificate admissions; possibly another representation |
| LC-R8 | Finite pending work and continuing cleaner service guarantee old-record fairness | #17 two-slot and reset-cursor lassos | Finite captured inventory with a monotone progress measure |
| LC-R9 | A bounded physical cursor covers arbitrarily moving stable identities | #17 bidirectional relocation lasso | Movement barriers, stable allocation, structural snapshots, captured identity lists |
| LC-R10 | Current-deadline validation always guarantees instance-directed deletion | Due new incarnation can replace an old token target (#17) | Current-state TTL deletion remains safe if deadline check+remove is atomic; extra identity needed only for the stronger contract |
| LC-R11 | Independently accepted static transaction graph views are compositional under concurrent union | G1={0->1}, G2={1->0}; each accepted, union cyclic (#17) | Complete graph theorem; explicit publication/finalization protocol is still open |
| LC-R12 | One-hop backward summaries can replace the exact transitive certificate | #17 three-cycle and 226 accepted cyclic graphs through n=4 | Exact backward closure, or a separately proved sound approximation |
| LC-R13 | The measured scalar/coverage/cohort/inbox implementation establishes a general engine win | Independent recomputation and missing semantic stages | Scoped mathematical findings and early algorithm research retain value |

## New audit deductions and their stage

| ID | Deduction | Evidence | Current stage |
|---|---|---|---|
| LC-N1 | Dependency-ideal width bounds total information and restricted fixed prefix-stream partitions | `FRONTIER_DERIVATION.md`; 5,231 posets / 101,658 ideals | Known order-theory consequence newly connected across these tracks; no novelty claim |
| LC-N2 | A protected physical scan with an explicit crossing-migration barrier preserves coverage without an ideal atomic handle resolver | `MIGRATION_BARRIER.md`; 11 positive / 2 negative SC cases | New local positive control derived using known collector reasoning; not a production implementation |
| LC-N3 | Tree-incidence path repair has an internal ghost at every proper partial update, but ordered-prefix residual support remains at most two | `PATH_BOUNDARY_CERTIFICATES.md`; 32,766 subsets / 119 prefixes | Cross-track mathematical result with an explicit unresolved publication protocol; promising scientific lead |
| LC-N4 | Initialization can change a particular early comparison outcome without invalidating its original active-window report | `MEASUREMENT_AUDIT.md`; #4 setup-inclusive secondary calculation | Measurement-scope finding; not a confirmed performance advantage |

## Unresolved research questions that should remain open

1. Bind constant-support path residuals to a safely readable intermediate representation, while locating only relevant pending descriptors and charging every metadata/lifetime cost. This is the highest-priority connection to the new encoding construction.
2. Determine when current observation equivalence is preserved by all legal future updates. Restricting reachable layouts or shared lifetimes is legitimate only when the actual operation contract supplies the invariant, or when escapes have a charged correct path.
3. Obtain a dynamic dependency-certificate representation whose maintenance cost is lower than the strongest known controls. An offline chain bound is insufficient for irreversible online streams; new edges and reassignments must be charged.
4. Extend finite maintenance progress to a real dynamic directory with an explicit movement/borrow protocol. Compare the crossing barrier, stable allocations and structural snapshots with both live-record and retained-capacity costs.
5. For generic owned extraction, specify completion/progress under a deliberately paused non-Clone borrower. A scalar speedup cannot answer this question, but it does not preclude amortized registration or restricted specialized paths.

These are staged questions. A partial theorem or slower first prototype is not rejected merely for lacking a complete engine; every later performance claim must still restore equivalent semantics.
