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
