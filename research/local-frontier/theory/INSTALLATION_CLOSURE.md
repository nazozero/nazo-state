# A limited closure certificate for delayed installers

**Status: conditional theory plus a small SC identity model; not implemented in
the native prototype.** The ordinary prototype has one admitted writer per
shard, no helper installers, and no shared transaction descriptor. This note
only completes the delayed-installer question inherited from C4's
`DISJOINT_COMMIT_FRONTIER.md`. It is not a reason to add MCAS to the hot path.

## 1. Closing a present pointer is not closing a possible future pointer

Let immutable descriptor T have possible physical targets `s` in finite F.
An installer can replace physical identity `X_s` with an occurrence `D(T,s)`
using a CAS. A helper may have observed T undecided and then paused before its
CAS. Another actor can abort T and clean every **currently installed** D. If an
untouched target remains X, the paused helper can still install D after cleanup.
Its temporary hazard protects T only until the helper exits; after it clears,
the newly installed target can expose T to a future reader. Thus present-support
zero plus one hazard scan is insufficient.

One sufficient closure rule is to consume the expected **physical incarnation**
at every possible target:

* A terminal D is replaced by a fresh plain capsule for the chosen logical value.
* On abort, a target still equal to X is also replaced by a fresh plain capsule
  with the **same logical value and same native support** as X.
* A target already advanced to an unrelated identity can close this descriptor's
  possible installation there; it does not transfer that other operation's
  native destruction responsibility to T.
* Never restore or republish X. The expected allocation must remain protected
  from address reuse for every helper still able to CAS against it.

After every target differs from both X and D, no delayed `CAS(X,D)` can recreate
physical support. The descriptor can be retired after this closure and after
all reader/helper interpretation permissions have ended under a separately
proved acquisition/reclamation protocol.

## 2. Conditional theorem

Assume a finite target set, immutable expected identities, exactly the stated
installation predicate, no physical identity resurrection/reuse while a stale
CAS is possible, and a settled one-way descriptor decision. Assume all descriptor
users already have correct lifetime protection; this note does not construct
that protection.

For target s, let `c_s` be an observation or successful CAS establishing
`word_s != X_s` and `word_s != D(T,s)`. Because future installers compare only
with X, and X can never return, no installation of D can succeed after `c_s`.
The closure fact is monotone. Consequently the `c_s` observations need no common
simultaneous cut: after their last observation every target remains unable to
expose or reinstall T. Waiting out interpretation permissions can then establish
absence of future users, rather than merely absence of current pointers.

This is a statement about the preimage of the installation predicate. It does
not prove MCAS decision correctness or lock-freedom. Abort cleanup can require
extra O(|F|) neutral publications even for targets never acquired. A paused
installer may retain expected identity metadata. It has not been shown cheaper
than a status-conditioned installation primitive, a permit counter, a reviewed
MCAS implementation, or the simpler local blocking protocol.

## 3. Physical identity is neither logical version nor native ownership

Rewriting an untouched abort target must preserve its logical version if the API
requires an aborted attempt to have no logical effect. A new **physical capsule**
does not automatically mean a new logical expected-View version, a fresh native
value, or a second owner. Its ownership transition must transfer the existing
current support once. A concurrent writer that already changed the target owns
its own native transition and deaths; T cannot infer ownership merely because
its expected identity is absent.

If implementations use raw pointer equality, keeping only the descriptor alive
is insufficient unless that protection also prevents expected X's allocation
from being reclaimed/reused. Otherwise a new unrelated allocation at X's old
address can satisfy the stale CAS. The finite model has mathematical fresh
identities and therefore assumes this no-ABA premise explicitly.

Likewise, preserving descriptor allocation does not freeze its interpretation.
The inherited witness remains: a snapshot resolves A through undecided T,
T commits, then it resolves B through committed T; both physical words remain
T throughout. Raw-pointer equality accepts a nonexistent mixed snapshot.
Resolved logical identities and their joint validation, or equivalent exclusion,
are still required. Expected-identity closure answers a lifetime question only.

## 4. Executed model and precise remaining scope

`../models/installer_closure.py` enumerates two targets, three prevalidated helper
permissions (including two helpers for one target), a one-way abort/commit,
per-target cleanup, optional independent plain-identity advances, and descriptor
reclamation after all helper permissions end. It checks that each cleanup is
logically neutral and no freed descriptor remains in a physical target.

The positive `fresh_all` variant closes every expected identity. Negative controls
either clean only installed D occurrences or restore X on abort. Both produce
concrete late-installation/reclamation failures. Complete short witnesses, counts,
and source SHA-256 are in `../results/installer-closure-model.json`.

No helper acquisition races, aggregate snapshot reader, arbitrary transaction
graph, Rust weak-memory execution, allocator ABA, native ownership implementation,
helping progress, or performance campaign are claimed by this small model.
Those obligations remain separate. For the current callback-scoped workload the
native implementation already avoids the descriptor problem through local writer
exclusion, and the added machinery is not justified without measured need.

