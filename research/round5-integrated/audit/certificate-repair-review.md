# Independent review of the certificate-repair connection

Reviewed `theory/CERTIFICATE_REPAIR.md`, SHA-256
`74cdb7205c3818e50e9eb80a26e347360124131b0aa29a8c4447ff732b89d4b5`.
The reviewer did not author that document or the C1–C4 physical controllers.
This is an independent proof/scope review, with no additional finite search,
test execution, build or hardware campaign.

**Verdict:** no mathematical blocker found in the stated finite selector
criterion or its scoped I/Q/P/TTL specializations. The result is an elementary
indistinguishability connection, not a new general abstraction theorem,
efficient optimization algorithm, or complete future-state quotient.

## 1. Finite selector and physical command domains

For one fixed admitted operation, identical complete observations force an
observation-only repair to choose the same auxiliary value. It must belong
to every indistinguishable successor's legal family, which proves necessity
of the intersection criterion. Nonempty intersections suffice because the
finite certificate domain can be ordered and a first member selected.

The finiteness and cost qualifications matter. This existence proof does not
provide a practical way to enumerate an implicit predecessor fiber. The
document explicitly charges selector computation/table storage and all native
work, rather than converting set existence into a constant-time algorithm.
The native transition's correctness, admission and output contract are assumed
before applying this auxiliary-selection result.

The repair-command variant correctly avoids intersecting raw successor arrays
for states with different untouched native values. A common command may move
different concrete owners while obeying the same positional rule. Its allowed
set must include ownership and movement-budget obligations. Merely finding an
admissible endpoint for each state is weaker than finding one command valid
throughout the whole observation fiber.

## 2. I's exact cache and adaptive leaf

The fixed primary source
`5ea541e1f539a662b3a74b5e3faacbdf90167472` was reread at
`research/issue24-round5/theory/TRANSITIONS.md`.
For already determined replacement assignments a and control update b,

`s' = s - C P_J r + C E_J a`

requires `C P_J r` to be constant on the observation fiber. With
`H_I=[C;R_I]`, this is `ker(H_I) subseteq ker(C P_J)`, equivalently the
stated row-space inclusion. The document correctly preserves the separate
logical-output and physical-image conditions. It does not claim that cache
repair alone supplies a valid physical state update.

The later source `b3e9a72532474f62e3a9113552843ffa9e16531a` was reread at
`ADAPTIVE-COMPLETION.md`. Its leaf is the actual affine domain `r0+K`.
Two annihilation obligations constrain variation within K, while the center
image condition establishes that a usable command exists for that particular
leaf. Imposing the global fixed-footprint image condition on every adaptive
leaf would be too strong. The added subsection states this distinction
correctly and makes no implementation-cost claim for the finite minimax search.

## 3. Conservative TTL interval and sharpness

The legal gate values form the lower interval `[0,E(S)]`. Therefore zero
always establishes existence but can destroy the performance purpose. The
maintained `min(L,e)` policy is separately specified and followed by paid
native repair. Equal gates are not asserted to determine equal states or
future TTL outputs.

The sharp-survivor argument is sound within its declared information domain:
an indistinguishable unobserved survivor can attain L, so a universally valid
new bound cannot exceed L (or `min(L,e)` when an incoming constraint is added).
It must not be extended to a domain that supplies another lower bound or
rules out that witness. Known empty support and a known sole replacement
remove the unknown-survivor premise and permit the stronger exact answers
described in the document. Those refinements are explicitly unimplemented.

The false-scan charging statement remains restricted to the injective,
unclipped domain. A refresh ends each charging interval, so two false scans
cannot charge one invalidation. Saturated/pre-anchor equality can force
fallbacks without another mutation; correctness still comes from native
deadline comparisons, not this amortized bound. The independently executed
C4 boundary tests and implementation review are separate evidence.

## 4. Q physical compatibility and P support evidence

Q's fixed R2 `eebc84266b024631b0f0bb3d098c53e8f38a846f`
`POINTER_INTEGRATION.md` was reread. The two-owner counterexample is valid:
fixing the earlier deadline at slot 0 and demanding descending identity order
can select disjoint layout sets. C1's pair and C3's separate route-pair/packed
controls have different constructive solutions to that compatibility problem.
The ephemeral stable-address order preserves exact identities under the
current guards; it does not provide concurrent publication or durable IDs.

P's earlier source `eaf4386f2fa3b5464b5caf9ff39373c3ba1d147b` and later
source `952fc56362fba0abbf2261f271c47c6ad1fcaac6` were read at their fixed
support, ownership-return and edge-support documents and relevant Rust paths.
The later subsection correctly narrows the candidate domain: a consumed exact
death proves absence from current and successor roots, whereas an arbitrary
old birth owner does not. This justifies omitting positive-current-support
marking for those candidates while retaining historical permission checks.

One-shot edge delivery, immutable cached hashes, pending deaths surviving
late Owner arrival, and paired death/Owner removal before destruction or
owned return are essential. They are not replaced by the generic intersection
criterion. The newer removal ticket establishes an actual delayed owning-return
path, not immediate ownership while old borrows remain. The document preserves
these distinctions and does not add P's collector to the guarded C4 engine.

## 5. Effects, persistence and the unimplemented tile

The observation-domain restriction correctly includes callback invocation,
ownership responsibility and durable decisions where the claimed contract
observes them. An auxiliary selector does not authorize another FnOnce call,
publish a synchronized losing proposal, or treat runtime addresses as recovery
identities. Lazy decoding explicitly excludes equivalence of externally
observed codec side effects and historical invalid-payload rejection.

The eight-cell tile arithmetic is correct for the stated eight-byte-pointer
target: one 64-byte gate line plus eight 56-byte rows totals 512 bytes. Six of
those eight rows cross a 64-byte boundary. This is only a possible layout:
it would require compact row packing rather than reusing a 64-byte-aligned
JointCell unchanged. The document declares it unimplemented and charges
fingerprint extraction, possible extra line accesses, coherence and partial
tile slack. No measured cache event or performance improvement follows.

The later FnOnce/TTL rebase counterexample in `../visibility-review.md` §11
reinforces the declared-domain rule: writer exclusion alone does not make
an observed finite TTL predicate stable for readers that bypass that exclusion.
That counterexample is a future composition constraint, not a flaw in the
reviewed finite selector or in C4's guarded execution.

The primary abstract-interpretation antecedent cited by the document is a
proper attribution boundary. This review does not certify worldwide novelty
or turn the elementary intersection proof into a new general theory. Its
useful contribution here is making the otherwise different repair obligations
and their missing information explicit before changing the full execution path.
