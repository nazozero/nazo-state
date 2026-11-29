# Final report and F handoff semantic review

Reviewer: contract-review agent. Read `REPORT.zh_CN.md` and `F_HANDOFF.md` in
full, then checked the added durable-health qualification and the narrowed
conflicting-writer lifetime statement. This is a final documentation review;
no tests, benchmarks or numerical measurements were rerun. The earlier source
reviews and recorded correctness validations remain the supporting evidence.

**Verdict: no remaining semantic handoff blocker found for the stated public
contract and the narrow final adoption patch.** This is not approval of a
different or stronger contract, a production merge, or a performance claim.

The documents correctly distinguish the final rejected-candidate Drop patch
from the frozen Stack benchmark implementation. Only two conditional-insert
methods are proposed for adoption. The unused native owner leaves the callback
through the existing result R, is destroyed after shard unlock, and finishes
destruction before a normal `false` or `Ok(false)` response. Accepted/expired
candidates retain the original native ownership path. No guard-array, fair
release, reference counting, deferred retirement queue or registration mode
is included. No measured throughput or tail result is assigned to the final
shorter expression.

The safe-reclamation explanation is correctly scoped: a usable borrow of an
arbitrary non-Clone native identity must end before unrestricted ownership of
that same identity can be returned. Infinite callback delay therefore prevents
a general finite completion bound for the conflicting writer that must return
that ownership; it does not impose the same bound on unrelated writers. The
documents retain the distinction between logical expiry, borrowed lifetime,
ownership transfer and physical destruction.

## Durable health ordering is permitted, but not event-by-event identical

The final existing durable `healthy()` check remains in place, but now occurs
before the rejected owner's Drop. In the old implementation that Drop occurred
inside the occupied-key callback, before the final check. A different shard's
concurrent I/O failure during the newly unlocked slow Drop can therefore allow
the new call to return `Ok(false)` where the old schedule could return `Err`.
The observed ordering and all possible overlapping-call outcomes are not
identical, and the handoff must not describe them as such.

This is compatible with the existing public contract: the occupied observation
can linearize while the operation is healthy, and a concurrent failure may
happen later. The API does not promise journal health at the instant the caller
receives a response; even the old final check could be followed by preemption
and a concurrent failure. This change widens that interval by the rejected
destructor's duration. Checks are not removed, rejection still appends no WAL
record, accepted mutations still require sync before publication, and normal
return still follows synchronous candidate destruction.

The added qualification in both documents states this boundary. If F imposes a
stronger contract covering failures that first arise during user destruction,
it must reassess this patch under that separate requirement. No extra health
check is justified merely by the existing contract.

The staged-candidate failure boundary is also correctly retained: an owner
already moved into Change whose encoding or commit later fails may still be
destroyed under `mutate` protection. The patch does not claim to move every
failed-write destructor, or arbitrary callback-local destructor, outside locks.
The existing no-panic/no-reentrancy requirements are unchanged.
