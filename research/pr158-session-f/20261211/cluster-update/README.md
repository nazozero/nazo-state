# Session F — Cluster UPDATE final role

## State of this checkpoint

Base: `4b416d3c74691510a3a2bec69d119de93d9d2979`.

This is a source checkpoint for a candidate implementation and normal regression
tests. Rustfmt, diff checks and the source extraction checks below have run.
Compilation and database tests have **not** run. No parent failure experiment,
performance measurement or third-party target was executed for this checkpoint.
The independent automatic-demotion admission candidate is not included.

## Production change

An UPDATE message contains a header reporter and a payload claimant. Their IDs
need not be the same. The old accept path ignored the payload observation's
`changed` result and selected the header reporter after the local primary lost
all of its slots. This can omit the required role update, or select a reporter
which does not own the final transferred local slot.

The candidate preserves the existing observation order: header first, payload
second, using the unchanged `State::observe` and `State::refresh`. It records a
slot belonging to the old local primary before the header. If local slots remain
before the payload, that record is replaced by the last remaining local slot.
The chosen bit is the highest set bit because the existing observation loop
processes slots in ascending order: when an observation empties the local
primary, that is its last transferred local slot. Once both observations have
been normalized, the final `State::owner` of this concrete slot supplies the
successor ID, shard, epoch, slots and address.

This does not choose an arbitrary node or introduce an election. The existing
epoch and ownership acceptance rules are unchanged. In particular, the presence
of a newer payload does not by itself select that payload as upstream: a control
case retains the reporter when the payload leaves the recorded final slot with
it. When the header takes only the higher local slots and the payload takes the
remaining lower range, the record moves to that remaining range before payload
observation.

Only UPDATE performs the additional bitmap scans. Ordinary heartbeat/PONG
demotion keeps the existing reporter selection. The original UPDATE save and
the original header-change save remain in place. A payload-only remote change
uses its existing UPDATE save; it does not gain a redundant header save. A newly
handled local role change uses the existing final-role save site. No persistence
batching, wire format, role admission, quorum or failover algorithm is changed.

## Candidate regression definitions

The test fixture uses the normal packet encoder and actual accept path with
local reserved endpoints. Successful observations check the live role and the
role reloaded by the same state decoder used by normal startup, including the
configured follower upstream. They do not perform full synchronization with an
upstream server and do not prove every crash window.

Ten test functions are defined:

1. Unchanged reporter with a newer payload winner.
2. Reporter address update with a different payload winner.
3. Header transfers the higher local range; payload transfers the remaining range.
4. Header empties the primary; payload reassigns its final transferred slot.
5. Header empties the primary; payload leaves that final slot with the reporter.
6. Ordinary successor heartbeat retains existing demotion behavior.
7. Header and payload have the same target; repeated updates and unrelated metadata do not retarget the resulting replica.
8. A stale UPDATE preserves the local primary and replica target.
9. A partial UPDATE preserves the local primary's remaining slots.
10. Unknown or empty payload targets do not create a follower.

The exact function names and source hashes are in `static-review.json`. These
are test definitions, not runtime pass counts.

## Startup decoder extraction

`State::restore` is extracted from `Cluster::open` so the tests can reload the
actual published file through production decoding without opening an unrelated
cluster listener. The decoder body is byte-identical apart from replacing the
original file expression with its path parameter; all initializers are unchanged.
Reversing the extraction reconstructs the complete base `cluster.rs` byte for
byte. `verify_static.py` checks these facts without compiling or starting a
database.

## Remaining boundaries

- This role correction must be composed with the separate admission/fencing
  change before claiming that an automatic transition drains admitted work.
- Existing save points still allow intermediate configurations before a complete
  successful role transition. This checkpoint does not claim new crash atomicity.
- No claim is made about upstream data synchronization, arbitrary network delivery
  schedules, cluster-wide linearizability, physical power failure, or performance.
- The source manifest must be regenerated from the full staged Git tree, not from
  the sparse working directory.
