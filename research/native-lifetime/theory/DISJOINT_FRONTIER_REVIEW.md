# Independent review: disjoint publication frontier

## Scope and verdict

Reviewed [DISJOINT_COMMIT_FRONTIER.md](DISJOINT_COMMIT_FRONTIER.md), final
SHA-256 **cf160315d0ab8a56aef7fc19ebb09d698ef8dd6e76eaf997c2654d551179e40a**.
The reviewer is the measurement agent, not the note's author. This was a
read-only mathematical and contract review, with direct inspection of the
current `SnapshotGuard::commit` implementation and both cited primary MCAS
sources. No prototype was edited, no model was executed and no experiment
was run. This review adds no timing evidence.

**Verdict: no blocking issue for publishing this as an unimplemented research
boundary.** The note consistently distinguishes proven conditional statements,
hand-derived counterexamples and missing implementation obligations. It does
not establish a new executable algorithm, progress guarantee, universal cost
lower bound or hardware advantage.

## Contract and finite witnesses

1. **Same-base exclusion is valid for the existing interface.** The current
   implementation creates a fresh View even for an empty/no-op change list,
   and compares the entire protected expected View pointer at publication.
   After one success, that protected identity cannot become current again.
   Thus two proposals with the same expected View cannot both succeed.
   The conclusion concerns permitted outcomes, not the number or location
   of physical CAS instructions.

2. **The proposed footprint operation is correctly identified as a different
   API.** Its read footprint must include decision dependencies, absence and
   predicate checks, relevant layout state and write preconditions. The
   symmetric condition excluding each write footprint from the other's read
   and write footprints is sufficient for semantic independence under those
   declarations. Disjoint writes alone do not suffice: the two-variable
   read/write-skew example has no serial explanation for two successes.
   Acquiring the entire read/write union may unnecessarily serialize shared
   read-only dependencies; the note expressly leaves that implementation
   cost unresolved. Arbitrary private `FnOnce` computation is not replayed.

3. **Witness A is a valid SC fracture.** A descriptor's physical identity
   can remain unchanged while its decision changes which logical Roots the
   reader obtains. Rechecking only the two raw descriptor words therefore
   accepts a pair that never existed. Protecting allocation lifetime does
   not freeze interpretation. The added cross-descriptor example is also
   valid: after T1 produces A1 and T2 depends on A1 before producing B1,
   combining A0 with B1 has no common cut. Memoizing each descriptor's status
   independently does not establish aggregate consistency.

4. **Witness B separates native and descriptor lifetime correctly.** Cutting
   an anchor shard does not close another shard's publication path to the
   shared descriptor. The delayed-installer extension remains a valid
   obligation even when the helper temporarily protects the descriptor:
   retirement may wait for that protection, but freeing after its release
   is still invalid if the helper left the descriptor newly installed.
   The trace targets the stated insufficient rule, not a claim that an
   existing reviewed MCAS implementation follows that rule.

## Conditional composition claims

5. **Atomic decision is conditional on the missing protocol, as required.**
   Expected logical values must remain acquired through the decision, only
   the decision may change their interpretation, stale installers must be
   controlled, and all descriptor/Root accesses need safe admission. Under
   these premises, interpreting expected Roots before commitment and new
   Roots afterward gives one publication point. This does not construct
   those premises cheaply or prove lock-freedom.

6. **The protected resolved-Root double-collect proof is sound under its
   stated premises.** Each grant and validation must be a linearizable read
   of the logical Root, all grants must precede all validations, and the
   original grants must remain protected throughout. Equal identities,
   prohibited logical republication and prevented allocation reuse make
   each shard stable on its grant-to-validation interval. Their intersection
   contains the interval from the last grant to the first validation.
   The accepted vector consequently exists at a common instant. Raw-word
   validation or per-descriptor status memoization does not satisfy these
   premises. Construction of the safe logical reads, extra descriptor
   protection and aggregate validation remains unimplemented. Retrying
   forever, simultaneous slot demand and per-shard work are explicitly paid.

7. **The native partition is a valid restricted composition statement.**
   Fixed shard homes and no identity migration/duplication make the local
   native ownership sets disjoint. Actual-predecessor inheritance, fresh
   births and once-only decision transfer then compose the C4 partitions.
   The displayed stable buckets retain C4's additional local cut bundles
   and RAII destruction batches during intermediate steps; they are not a
   license to omit temporary ownership. Moving an identity across shards
   or exposing prepared births to helpers requires a new proof. Descriptor
   metadata, future installer capabilities and helper-accessible proposals
   are correctly excluded from any automatic native-partition guarantee.

## Resolved precision suggestion and prior-art boundary

The initial review suggested that "validate the entire captured vector"
could be misread as a physical per-component reread lower bound. The final
revision requires preservation of the whole-vector equality predicate by
component validation **or an equivalent certificate**, and explicitly denies
that universal physical-read conclusion. This resolves the only wording
suggestion; it does not change the argument.

The directly checked [Harris et al. 2002 official publication page](https://www.microsoft.com/en-us/research/publication/a-practical-multi-word-compare-and-swap-operation/)
supports the note's prior-art attribution for CAS-based concurrent
nonoverlapping multi-word updates. The [Guerraoui et al. 2020 paper](https://drops.dagstuhl.de/storage/00lipics/lipics-vol179-disc2020/LIPIcs.DISC.2020.4/LIPIcs.DISC.2020.4.pdf),
especially its introduction and impossibility section, supports the scoped
lock-free, disjoint-access-parallel lower bound on distinct locations CASed
in some execution, and the deferred-cleanup/epoch/stale-installation
discussion. The note does not extend that result to every native state
engine or infer a necessary global CAS word.

No mathematical or measurement blocker remains for this note's stated scope.
The next descriptor protocol and finite model must still discharge these
premises before any implementation or performance conclusion follows.
