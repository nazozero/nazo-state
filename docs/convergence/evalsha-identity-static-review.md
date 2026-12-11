# EVALSHA identity candidate: independent source review

Reviewed common-oracle parent `e3956b8bd24c7da295274a5f34a86545fa5dbf7d`,
production candidate `5909107458c1cf3987329cbb147e10f0251c716d`, and documentation
head `19ccc5b9b2d02f155fc262ffdcfb8c7705dd482f`. No source modification, staging,
Rust build, server/test execution, benchmark, publication or PR comment was
performed in the reviewed worktree.

## Product delta

The only production file changed is script.rs. `Scripts::lookup` has exactly
one caller, inside `Prepared::new`. Normal script execution and staged/EXEC
execution share that constructor. Function-library selection returns before
the changed EVALSHA branch, so FCALL identities are unaffected.

Every cache insertion comes from `remember`, called at two sites: SCRIPT LOAD
with `digest(source)`, and successful EVAL preparation with `digest(code)`.
Both use the entire original source including any flags header, and preserve
the source bytes. A successful lowercase lookup therefore already equals the
canonical saved key. It is technically the normalized request String, rather
than a cloned map key, but successful map equality supplies the same identity.
The candidate moves this already allocated String into Prepared rather than
hashing the retained source a second time.

Invalid UTF-8 still returns None before locking. Other malformed spellings
still follow the same ASCII-lowercase and exact map lookup, with no new syntax
validation. Case-insensitive EVALSHA/EVALSHA_RO verbs still pass through the
same uppercase classification. `SCRIPT EXISTS` retains its existing separate
case-sensitive behavior; the tests correctly query it using lowercase hashes.

Equal-key/collision behavior is unchanged: remember retains the first source
when a key is already present; an equal complete-source digest is still that
same identity for either source. No collision was generated or executed by
this review. The change relies on the cache insertion invariant, not on a
claim that the hash cannot collide.

The remember and SCRIPT command function bodies are byte-identical across the
production delta. Lookup's LRU search/remove/push and source Arc clone are in
the same order under the same mutex. No pin, capacity, flush, scope, storage,
WAL or VM/GC ownership logic changes. The normalized 40-byte hit String now
survives VM construction instead of being freed before it; this is the
documented small lifetime cost. Source Arc lifetime remains unchanged.

## Common-oracle review

Both arms contain identical lua_runtime.rs bytes, SHA256
`a4e7975458d6bb53920201a984f0f5b3eedd9b9d35117fb264ba2b84e2d1a629`.
Candidate script.rs SHA256 is
`ebe5df0b463238bf65b1dfc2666db043e2834d165e542cbb5772ebd89e204b09`.

No obvious incorrect oracle assumption was found:

- Plain arrays and binary strings use the same RESP array/bulk form in both
  client protocols. The tested array contains no nil/false or other value
  whose representation changes between RESP2 and RESP3.
- Error checks get a complete EVAL reply then compare EVALSHA byte-for-byte.
  Explicit assertions require the whole-source SHA in runtime error identity,
  including the source whose flags header is stripped for compilation.
  `Flags::header` retains the header newline, so unchanged line numbering is
  a legitimate expectation.
- Plain Lua `error` produces the `-ERR ` prefix in this implementation. The
  legacy read-only write rejection uses the existing catalog error
  `-ERR Write commands are not allowed from read-only scripts.`; it therefore
  satisfies the tested prefix, and the full EVAL_RO reply is the reference for
  EVALSHA_RO. The counter must remain at two after those rejected attempts.
- Successful compile precedes cache insertion, while a normal Lua runtime
  error follows insertion. Accordingly the runtime-error source is available
  for EVALSHA and the incomplete compile-error source is absent.
- The complete-error comparison is an arm-local regression oracle, not a
  frozen Redis compatibility oracle. It is appropriate for this isolated
  change because EVAL's identity path is unchanged.

## Independent 500-entry sequence derivation

This is a count/order reasoning check, not execution of the Rust product.

| Step | LRU size | Total source rows | Relevant state |
|---|---:|---:|---|
| pinned LOAD + EVAL 0..499 | 500 | 501 | oldest 0 |
| hit 0, EVAL 500 | 500 | 501 | 1 removed, 0 retained |
| LOAD/pin 2, then EVAL 2 | 499 | 501 | 2 remains pinned, oldest 3 |
| EVAL 501 | 500 | 502 | 3 still present |
| EVAL 502 | 500 | 502 | 3 removed; 0, 2, pinned retained |

Default/SYNC/ASYNC FLUSH all use the same existing reset body in this source.
Each removes the entire cache and LRU; each reload stage in the test creates
one pinned source and one evictable source. The test's existence expectations
and the distinction between pinned rows and 500 evictable entries are correct.

## Review conclusion and limits

No blocking product or test-source finding. It is reasonable to proceed to
the four exact public executions (two names on each frozen arm) and actual
full-feature compiler/CI checks. This review does not mark those executions
passed. The common oracles cover EmbeddedCommands Memory under RESP2/RESP3;
TCP, Write/Sync, concurrent FLUSH, interruption and cross-platform execution
remain separate evidence scopes. No end-to-end performance benefit is inferred
from deleting a SHA1 pass.
