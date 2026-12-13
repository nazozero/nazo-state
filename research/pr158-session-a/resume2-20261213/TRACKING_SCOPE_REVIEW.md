# Tracking scope entry/exit isolation: local candidate

Base e711. `tracking-scope.patch` changes only the Hub scope entry and Scope Drop
boundary. The original Scope representation, enabled/registered Acquire loads,
transaction condition, cloned owners, CURRENT/ORIGIN updates, broadcast, implicit
field destruction and unwind order remain. Private active helpers keep their
normal optimization; they are not marked cold. The inactive wrapper is inline,
so an unused tracking capability need not enter the large helper's stack frame
or call its destructor body. No per-command branch, allocation or owner is added.

This is separate from H's held read6, whose original patch in
`7c4f71a6:research/pr158-session-h-cost/controls.json` changes Read construction,
finish and Drop. None of read6 is used. H's counters/access/statistics stay intact.

The retained f182 actual-default ELF contains a 223-byte Hub::enter and a
363-byte Scope::drop. Its inactive entry still reserves 168 bytes of temporary
stack before returning the empty scope. This is compiler evidence from
f182, not an e711 binary identity or an estimated throughput gain. The tracking
source blob itself equals e711 (`986ce7b2`); all source differences are fixed in
the patch and final test receipt. `tracking-scope-abi.json` also records the old
main/f182 loop sizes, which are not causal performance measurements.

All 21 existing tracking library tests passed on the final source, including
queued MULTI configuration, retirement, in-flight registration, failure/unwind,
stale generation and completion behavior. Source and log hashes are in
`tracking-scope-tests.json`. This is not a default-release result. A must restore
the original PR table files before producing this isolated candidate, then verify
actual default code generation, ordinary TCP/API behavior and the active/retired
tracking controls. No product adoption is authorized by these tests alone.
