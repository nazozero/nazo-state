# Frozen follow-up: infer phase from observable support and a local seal

Parent research checkpoint: C6
`4b73c51bee0afc3814e1ccd09a294ef6521e39a4`.
This is a new restricted construction, not a mutation of the accepted general
anchor swap/replace API. Two independent mathematical reviews support the
argument; the dedicated prototype and finite acceptance are still pending.

## Hypothesis and scope

Only hidden-root-to-visible single replacements are admitted. The public query
domain excludes the root. There is one serial writer per encoding; generations
never wrap. There is no cleanup, abort or swap in this interface.

Install the path from parent(target) toward root with a fresh generation and
seal=0. Install target's incident edge last with seal=1. Keep base and delta as
in the accepted anchor representation. A visible reader collects its incident
words, computes the local maximum G and coefficient rho, and accepts the
maximum-generation deltas iff a local maximum-generation seal is present.
Older deltas are committed. It then validates exactly the collected full words.
No remote phase word is read and no anchor address is stored.

Why this might be enough: a committed maximum G at a changed visible coordinate
has its own last edge and seal locally. At any other touched visible coordinate,
the two complete path increments cancel. Later replacement of either increment
would introduce a larger local generation. Thus a nonzero local maximum residual
without a seal can only belong to a pending operation. This argument does not
apply to the hidden root, swaps, generic batches, abort or cleanup.

## Charged representation

One actual AtomicU64 can use base16/delta16/generation31/seal1. The explicit
finite modifying-generation budget becomes 2^31-1. This increases the horizon;
it does not justify wrapping or infinite paused readers. A successful visible
point attempt reads at most 2d <= 6 local words, with no remote phase load and
no reader writes. Constant writer scratch and exactly L data stores are retained.
Initialization, edge-update loads, operand reads, retries and SC store lowering
remain real costs. N visible positions still require N edge words.

## Negative control

On the five-vertex arithmetic tree, initially all zero, query visible vertex1.
History A replaces vertex4 by1 and has installed edge0 but not its last edge3;
vertex1 must still be0. History B replaces vertex1 by1 with edge0 as its direct
commit; vertex1 must be1. If the seal bit is erased, both local collections have
identical (base,delta,generation). The bit separates these states in this grammar;
this is not a universal one-bit synchronization lower bound.

## Acceptance plan and budget

1. Save a dedicated proof, independent checker, Rust module and history harness
   before the expanded run. Do not change already accepted anchor behavior.
2. Run exact Rust1.100.0/Edition2024 format, lint and focused tests; then check
   actual deterministic and threaded histories with the unchanged direct-array
   replacement specification. Record every invocation/response without using
   the candidate's commit event as the history oracle.
3. Independently enumerate root-hidden n=3..9, request depth<=2, values0..3;
   compare every coherent intermediate state with a direct visible array.
   Retain seal-erasure and hidden-root negative witnesses. Add bounded paused
   read schedules if required to exercise the new decoder.
4. Cap each command at60seconds. Preserve partial logs on timeout. Report proof,
   finite model and actual prototype evidence as separate stages; no performance
   or general multiwriter claim follows automatically.

## Subsequent acceptance record

The hypothesis above was preserved before the dedicated experiment. Frozen
C8 source `a9a3f969c2b460b81127ea04f86b3196514ccb48` subsequently passed all ten
focused acceptance commands, including 18 Rust tests, 80 actual seal histories
and the independent finite model. See `theory/LOCAL_SEAL.md` and
`results/verification-manifest.json` for the accepted contract and evidence.
This update does not change the originally recorded hypothesis or its limits.
