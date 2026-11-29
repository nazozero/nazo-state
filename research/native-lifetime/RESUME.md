# Recovery checkpoint

## C0 — restored inputs and frozen questions

- Issue: https://github.com/nazozero/nazo-state/issues/33
- Branch: `research/33-native-lifetime-round5`
- Parent: `f0c662d9da699985c03b158c7d0ae39c21e8d9f7`
- Q fixed input: `1778a60935b851e463d02cc05b3a7b50d20b8fd3` (#34 C9).
- Compiler checked: rustc 1.100.0 (0ef1bc386 2026-11-09), LLVM 23.1.5.
- Parent research directories and main are unchanged. No parent benchmark is
  pending, and no large experiment has started.

The parent native bridge's registry lock already supplied atomicity; Local
Seal on top was redundant. The actual open problem is safe first use, stable
native ownership, exact retained support and concurrent ownership transfer.

## Active hypotheses, not accepted results

- H1: immutable-layout root protection can be safely narrowed to the actual
  native object borrowed; its support and returned API must narrow together.
- H2: a no-resurrection rule for successful conditional updates gives a
  monotonic support cut for old allocations even when layouts grow/reorder.
- H3: one successful root CAS can publish conflicting prepared transitions;
  this removes a registry critical section but not the necessary shared
  linearization point or failed-CAS/reclamation work.
- H4: no bounded generation counter is needed if allocation identities are
  protected across validation and references use the validating load's
  provenance. Pointer-address ABA still requires a proof, not an assertion.

Two unresolved proof obligations must precede unsafe implementation: scanner
must not dereference an unvalidated/stale hazard announcement, and a scan must
not miss ownership transferred between a pinned old root and a new root.

## Next executable steps

Read `theory/LIFETIME_CUTS.md` and `theory/COMPATIBILITY.md` once the independent
derivations are available; settle one minimal correct protocol, preserve
negative controls, then implement the Rust ownership path. Use fixed reader
capabilities initially and charge registration, scans and allocations.

Before costly tests/timing: commit and push source, record exact commands and
budget here, then add an issue comment with the fixed SHA. Keep only compact
source-bound data; no binaries or large traces. Hardware is a shared guest;
affinity/CPU labels cannot certify physical exclusivity or PMU traffic.

## C1 — predecessor ownership cuts and native prototype

The initial candidate now has a scoped SC proof (`theory/LIFETIME_CUTS.md`)
and an independent code review (`theory/INDEPENDENT_REVIEW.md`). The successful
root CAS publishes a private immutable directory and its predecessor link,
transferring the old chain without a later enqueue. The sole collector cuts
the chain below a hazard-protected root and marks its native support plus
known Root and exact Entry certificates. The no-resurrection inheritance
condition lets it ignore unknown later roots without dereferencing stale
announcements. Same-slot Root-to-Entry narrowing changes the API's permission.

Implemented: arbitrary Eq+Hash keys and exact collisions, stable non-Clone
entries, sorted-hash directory, partial updates, multi-key conditional CAS,
dynamic insert/remove, explicit-time lazy TTL, exact normal destruction and
postcommit collector panic safety. No registry lock, per-object Arc, finite
generation counter, or separate retirement enqueue appears in this path.
The directory is still copied on every update; successful writes contend on
one root; reader registration is fixed; collection is single-owner and paid.
Remove does not yet return owned T. No durability or Q certificate engine is
implemented by this prototype. Full and projected guards have distinct rights.

The independent finite model checked 2,244 support histories / 33,660 prefix
comparisons, 12,778 acquisition/collection states, and 134 two-writer/two-cut
ownership states. Mutated controls retain concrete failures. These are bounded
SC checks, not full Rust weak-memory verification. Twelve Rust tests cover
non-Clone sharing, exact drops, pauses, collisions, dynamic layouts, multiple
writers, atomic pairs and user-code panic boundaries.

Before the full campaign, an actual release-binary smoke (nine processes)
and hot-loop disassembly were reviewed. All payload and ownership operations
were retained. One successful point read contains three xchg instructions
(Root announcement, narrowing, clear); whole snapshot has two. A proposed
Release narrowing proof is a NEXT hypothesis, not part of C1's measurements.

Next commands after this source checkpoint is remotely fixed:

    python3 research/native-lifetime/scripts/verify.py
    python3 research/native-lifetime/scripts/run_campaign.py --budget 300

The campaign has 32 conditions, three matched backends, separate throughput
and latency processes, three balanced repetitions, 180ms windows. It includes
1/2/4 genuinely conflicting writers, paired reader/write rates, online
collection and final drain. Maximum subprocess timeout is 30s. Preserve all
admitted observations and reversals. PMU probe in this guest returned ENOENT;
no cache-coherence counter or physically exclusive-host claim is permitted.
