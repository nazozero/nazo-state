# Session D: EVALSHA cache-hit identity reuse

Declared 2026-12-11. This is an unmeasured production candidate with common
public regression tests. No Rust build, test execution, service execution or
performance measurement was performed when preparing these commits. No adoption
or performance result is asserted.

## Frozen local identities

- Base: `f88f13183698c324c4c2331d8beedb5266ec4f15`, tree
  `614603518d541a606db5c1d8aad96909dd071bcb`. This is the local equivalent of the
  published running-detail revision `20e61073eadb9ff165da3f4ca4737c1ad8808634`.
- Common-oracle parent: `e3956b8bd24c7da295274a5f34a86545fa5dbf7d`.
- Production candidate: `5909107458c1cf3987329cbb147e10f0251c716d`.
- Public test source SHA256, identical in both comparison arms:
  `a4e7975458d6bb53920201a984f0f5b3eedd9b9d35117fb264ba2b84e2d1a629`.
- Candidate `script.rs` SHA256:
  `ebe5df0b463238bf65b1dfc2666db043e2834d165e542cbb5772ebd89e204b09`.

Published commit identities, actual source hashes and executed gates must be
recorded separately by the runner. The historical bootstrap/bridge studies did
not test this delta; their performance observations are not its baseline result.

## Removed work and unchanged boundaries

Before this change, `Scripts::lookup` converts an EVALSHA argument to UTF-8 and
allocates its ASCII-lowercase spelling, promotes an eligible source in the same
LRU, and looks that string up in the source map. Only a hit returns a cloned
source Arc. `Prepared::new` then parses the header and compiles a fresh VM chunk;
after successful compilation it hashes that entire source again and formats a
second lowercase identity string for errors and running details.

The source map keys originate from the complete-source digest in EVAL or SCRIPT
LOAD. A successful lookup therefore already has the identity of the returned
bytes. The candidate returns that existing normalized String with the same Arc,
and moves it into Prepared after successful compilation. EVAL still computes
its digest at the original successful-compilation point. SCRIPT LOAD, cache
insertion/pinning, LRU promotion/eviction and FLUSH are unchanged. There is no new
hash syntax validation: invalid UTF-8 still misses and all other spelling
validity is still determined by the source-map lookup.

This removes one source-length SHA1 pass, one digest formatting operation and
its output allocation on a successful EVALSHA/EVALSHA_RO preparation. It retains
the already allocated 40-byte normalized identity through VM construction,
where the parent would have freed it before that construction. It does not
remove parsing, bytecode generation, fresh VM/GC construction, bootstrap work,
argument/reply conversion, native command dispatch or transaction work. The
change does not create a bytecode cache or a cross-heap Lua object owner.

The source Arc remains held across compilation as before. No extra lookup,
lock, global allocator, unsafe code, storage representation, native scope or
WAL publication change is introduced. Existing source hashes and flags-header
identities remain complete-source identities rather than stripped-body hashes.

## Common public regression oracles

Both tests are in the existing `lua_runtime` integration target and use only
the public EmbeddedCommands command API, with fresh runtimes under RESP2 and
RESP3. They are present without change in the parent and candidate.

1. `evalsha_identity::cached_script_identity_matches_eval_for_all_sha_spellings`
   exercises SCRIPT LOAD, lower/upper/mixed SHA spellings, case-insensitive verb
   spellings, EVALSHA_RO, flags-header sources, binary key/argument/value replies,
   distinct sources with nested errors and byte-identical EVAL/EVALSHA error
   identities. A write followed by an ordinary Lua error retains its accepted
   INCR; read-only attempts preserve the resulting stored value. A compile-error
   source remains absent, and malformed or unknown identities keep NOSCRIPT.
2. `evalsha_identity::evalsha_hits_preserve_eval_lru_pins_and_script_flush`
   fills the public 500-source EVAL LRU, hits its oldest member via uppercase
   EVALSHA, verifies the next eviction, promotes an EVAL source with SCRIPT LOAD,
   checks that EVAL does not unpin it, and verifies capacity/eviction outcomes.
   Default, SYNC and ASYNC SCRIPT FLUSH remove both EVAL and pinned sources;
   explicit reloading and fresh EVAL then work again.

These are common functional gates, not proof of a speed improvement. They do
not claim new TCP, Write/Sync recovery, interruption, concurrent FLUSH, crash or
cross-platform evidence. Existing integration and persistence gates retain
their own role. A future full-feature performance panel should include ordinary
GET, EVAL and FCALL controls plus actual EVALSHA workloads at more than one
source length, with complete public-command timing and source compilation
inside that timing. Merely timing SHA1 separately cannot accept this change.

## Preparation checks and remaining work

The two edited Rust files passed formatting with rustfmt 1.11.0-stable
(`20ddd01716`, 2026-11-25); `script.rs` used `skip_children=true` because the local
worktree is deliberately sparse. `git diff --check` passed. Only the changed
file rows were updated in the inherited full source manifest; absent sparse
entries were retained. A full runner must execute the existing manifest check.

Next: independently review the source and common oracles, run both exact public
tests on each frozen arm using actual full-feature artifacts, and inspect the
ordinary CI results. Only after correctness gates should an isolated,
predeclared full-path panel measure whether the removed hash cost is visible.
Retain neutral or adverse observations. This candidate may be too small to
produce an end-to-end gain; no result is inferred from the source simplification.
