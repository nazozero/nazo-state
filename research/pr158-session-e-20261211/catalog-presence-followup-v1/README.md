# Session E: raw catalog lifecycle and feature-union closure

Date: 2026-12-11. Source base: `24753e5a21bc504190a8a4bfbd5dd912e38481b2`.
This base has the same source tree as the parent-reported remote `39359498`.
No core/service build, runtime test, throughput run, or commit was performed for
this checkpoint. Full validation belongs to the dedicated parent/fix CI job.

## Finding and invariant

A service compiled without Search can link a core compiled with Search through
Cargo feature unification. Its admission must not interpret a false core hint
as permission to overwrite an imported HASH/JSON document. FT ownership means
that the raw physical FT row is retained, including an empty or malformed value.
It does not mean that the catalog decoded successfully, or that its TTL is live.
An expired retained row continues to own documents until an actual removal.
Replica mode / disabled lazy expiry must retain that ownership.

The inherited `has_catalog = invalid || registry.is_some()` was also not a
presence observation: malformed orphan FD metadata could make it true, and a
malformed-to-valid FT replacement could make it briefly false between two
independent atomic publications. The candidate replaces the existing one-byte
`AtomicBool` with one `AtomicU8` carrying INVALID and CATALOG_PRESENT. There is no
second state field. `has_catalog` uses one acquire load of CATALOG_PRESENT.
Full Search's existing `matches` error behavior still reads INVALID.

FT writers serialize through the existing catalog table guard. Their status
store remains at the old invalid-store point, after catalog decoding and before
the registry ArcSwap publication. FD writers use their original FD guard;
`fetch_or(INVALID)` preserves a concurrent FT writer's presence bit. A later FT
publication can still clear the conservative INVALID bit, as the old
`invalid.store(parsed.is_err())` did. This candidate does not redefine that
existing catalog/FD error-clearing policy or index epoch deferral.

## Mutation coverage

| Path | Notification boundary |
| --- | --- |
| ByteStore insert / insert_bytes | Actual committed post-image, under the original writer guard; compact, heap, and packed branches |
| replace_if_present | Accepted replacement, or an actually reclaimed expired metadata row; absent/retained failures do not publish |
| take / successful try_take / delete | Physical removal before the writer guard is released |
| update / update_borrowed | Reserved-metadata cold path records non-Keep; ordinary keys retain the original direct update call |
| fixed-width field edit | After prepare and commit succeed; reserved metadata only |
| borrowed same-extent two-key transaction | After its in-place copy, which bypasses apply_change |
| replace_many_slice / remove_keys_after | Accepted per-key post-images under the already held batch guards; deferred index admission is unchanged |
| persistence exchange_committed | After the existing commit callback succeeds and the physical mutation completes |
| persistence publish_borrowed / publish_put | Successful queue/direct publication under its original guard |
| replay renewal deletion | After physical removal while recovery owns the entire unopened store |
| read / read-many lazy reclamation | Only an actually removed expired row, before the read callback observes absence |
| sweep | Existing per-removed-row notification callback, while the same table guard is held |
| replay MissingDelete | Its committed physical tombstone/removal |

Existing set/put, ordinary transaction application, snapshot replacement, and
byte-patch notifications remain. `expire`/`expire_if`, Metadata, and Expiration
that merely change a deadline do not clear presence. `try_update_expiration`
can remove immediately and now clears it. Recovery suffix/fixed-field redo does
not change row membership; full core already rebuilds parsed catalog/FD state
before opening the store to consumers.

No new admission, query decoding requirement, or error conversion was added to
a raw ByteStore operation. Ordinary keys do not get a second hash-table lookup.
Reserved metadata may need a post-image lookup and full-core catalog decode;
this is correctness maintenance rather than a claimed ordinary-store speedup.
Full-core indexed routing already present in PersistentStore's higher-level
put/insert paths is unchanged. The public oracle uses raw `insert_until` or
raw transactions where that explicit physical-exchange contract is needed.

## Reusable evidence

- `production.patch`: five core production files only.
- `core-oracle.patch`: two full-core unit oracles: failed/Keep callbacks preserve
  generation, and equal-extent borrowed pair + field edit publish actual content.
- `search_catalog_raw.rs` / `common-oracle.patch`: seven public tests, reusable
  verbatim on the closure parent and fix. They require that parent's public
  `native_opaque_search_catalog` API and are **not** a direct 3207 replay oracle.
- `ci.patch`: two existing reduced gates include raw/list oracles; a new explicit
  service-off/core-on gate saves Cargo compiler-artifact JSON and checks the
  actual core/service features. It executes all selected tests without a filter.
- `committer-test-hooks.patch`: exact test-only helpers restored from archived
  commit 46710d; their accidental omission caused the previous CI compilation
  failure. Journal's existing real read-only-descriptor fault and sync counter
  are reused. No product feature is re-enabled to hide that error.

The public oracle includes 60 fresh Memory exchange/delete fixtures, compact,
heap, empty/valid/malformed catalogs, HASH and JSON source rows with TTL and
no-evict metadata, no partial MSET prefix, unchanged failed validators, 18
physical-expiration fixtures, 2/3/16/17/MAX_WRITE_KEYS raw batch dispatch,
oversized whole-batch rejection, duplicate-snapshot rejection, orphan FD state,
and 24 Write/Sync creation/removal/reopen fixtures. RESP2/RESP3 are exercised.
A bounded concurrent replacement test checks continuous physical ownership
across FT valid/invalid replacements and a separate malformed FD writer; it is
an invariant stress test, not a deterministic reproduction of an atomic gap.
It contains no throughput or timing claim. Failed durable fixtures are retained
and their paths are printed; successful fixture directories are removed.

The separate Adapter fix and `search_list_admission.rs` belong to
`evidence_environment`; this directory's production patch does not duplicate
them. The aggregate worktree contains those frozen changes and the new CI gate
expects the List oracle file to accompany publication.

## Validation limits and next execution

Rustfmt parsing/check, git diff whitespace check, reverse patch applicability,
YAML parsing, and embedded CI Python AST parsing are the checks performed here.
This is not a Rust type-check, Clippy result, runtime pass, persistence proof, or
performance acceptance. Run the exact same seven public tests first on the
closure parent and then on the candidate with the actual service-off/core-on
feature graph. Run the inherited reduced admission/fault tests and the full
Search order tests as well; do not substitute a core-only binary or a frozen
3207 binary without the ownership API. The normal product source manifest must
be regenerated by the parent after all cooperating changes are staged.

### Open shared semantic boundary

The cache in this patch tracks retained physical FT rows. The inherited
`native::catalog::scope` still tests the live `read.entry(FT)` view, and dynamic
Staged admission also consults the live lookup. A raw host can assign an expired
TTL to FT while retaining its physical row, so single-key and whole-scope
admission may disagree until actual reclamation. This is not declared solved
by this patch; parent/A own the shared semantic decision and a separate public
oracle will probe it. No product scope/pipeline semantics were changed here.

The final static lint sweep rewrote the two status-bit assignments as explicit
bitwise updates, avoiding a multiplication-by-one expression. The earlier
checkpoint is retained as `before-bit-expression-cleanup.patch`; the frozen
`production.patch` and manifest reflect the final equivalent form.

## Publication and remaining boundary

This checkpoint additionally includes the service Adapter indexed-byte forwarding
repair and independent List MULTI/EVAL/Write/Sync oracle. No product build or test
execution is claimed before CI runs. The CI union pipeline explicitly enables
pipefail; the earlier ci.patch remains a historical pre-pipefail snapshot.

PRESENT describes physically retained FT bytes. The existing whole-scope and
dynamic Staged catalog lookups use a live entry view. An expired retained FT
may therefore still expose a cross-entry-point admission difference; the
separate public oracle and shared architecture decision remain pending. This
checkpoint does not claim that boundary has converged.
