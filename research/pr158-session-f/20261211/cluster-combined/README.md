# Session F: combined Cluster admission and UPDATE successor publication

This candidate combines two independently tracked changes on the common
`4b416d3c74691510a3a2bec69d119de93d9d2979` baseline:

- Transition admission and failure fencing:
  `2817b710f6e3268f89d85f3bffcc59078226a451`, including the test-only native
  encoding type correction after the original `c07d219` CI compile failure.
- UPDATE final successor selection:
  `23ccd1dd589059f5f020e56721539234f8448af0`.

The separate research directories retain each input's claims, original failure
and validation records. Their outcomes do not substitute for this combined
source's own CI. At this implementation checkpoint, local validation is source
comparison, rustfmt and diff checking only. No local Rust build, database test,
old-version failure reproduction or performance workload was run.

## Minimal product integration

`cluster.rs` contains the UPDATE extraction of the existing durable-state
decoder into `State::restore`, together with the transition's removal of bus
startup from `Cluster::open`. The separate `Cluster::start` still runs from
the already-bound runtime. No decoder, saved schema or startup initialization
rule was added during this combination.

`bus.rs` combines the three overlapping regions as follows:

1. The transition's `RoutingPublication` and route predictor remain intact;
   UPDATE's `last_slot` helper is a separate function.
2. An observation that changes locally served routes releases state, closes
   service admission and drains admitted activities. The recursive Quiesced
   entry reparses the packet and rereads current state. Only there does a local
   transition compute `owned_slots` and the initial UPDATE witness. Nothing
   selected before the drain is captured by its closure.
3. The publication guard is declared before the inner state guard and is armed
   before the header observation. `header_changed`, the subsequent payload
   `changed |= observe`, and the existing test interruption point are all kept.
   Every existing UPDATE/header/final-role save remains inside this ownership.
4. If the header leaves local slots, the payload observes a newly selected
   remaining witness; if the header already empties the primary, its witness
   survives. The final normalized owner selects the replica identity, shard,
   epoch, bitmap and address. `configure` uses that address after releasing
   state. Only successful completion disarms the publication guard.

On an error or unwind, the inner state guard is released before the publication
guard sets the routing fence. Exclusive admission then reopens according to its
existing Drop behavior. Poison is not cleared. Already-replica nodes retain
the original `owned_slots` guard against opportunistic retargeting.

The source comparison recorded in `static-review.json` checks that the route
predictor and publication destructor are byte-identical to the transition
input, while the UPDATE payload/final-selection block, `last_slot` and decoder
are byte-identical to the UPDATE input. The other transition product files are
unchanged. These comparisons establish source composition, not runtime results.

## Combination-specific regression coverage

The two modules now contain 22 test functions: all 11 transition entries, all
10 UPDATE entries and one new combination test. The original 10 UPDATE test
bodies are retained unchanged. Their live/durable observation helper is shared
with the transition fixture, avoiding a second test implementation of restore.

| Regression | Added combined assertion |
| --- | --- |
| Existing `update_target_waits_for_admitted_service_write_when_sender_is_unchanged` | Hold actual service admission and primary history after the SET route/role checks. The UPDATE must close admission while leaving state readable, the old local owner and primary role unchanged, and the follower inactive. After the SET publishes and both owners release, assert its exact stored native value, final slot owner, replica metadata and configured upstream. Decode the actual saved file with `State::restore`, refresh and call normal `resume` on a fresh bound runtime; assert the same final target. |
| Existing `synchronous_reply_after_pending_publish_does_not_reenter_admission` | Run both the original heartbeat and a normal UPDATE with an unchanged reporter while the caller retains Exclusive/history after a real Pending publication. Require the explicit internal error and unchanged observed role, bitmap, owners, epoch, receive count, internal secret and saved file. Release the caller, supply the packet separately through background acceptance and verify the UPDATE's live and restored upstream. |
| New `failed_update_transport_fences_routes_and_retains_the_saved_target` | Reject the normal follower transport start after UPDATE's final role save. Require the exact failure, routing fence, released admission, inactive live follower and expected final slot owner. A newly admitted routed read must receive CLUSTERDOWN. The live role retains the saved target with no active upstream; actual restore/resume with transport available must configure that saved target. |

Fixtures reserve their loopback endpoints and use ordinary packet encoding,
Registry ownership, native SET execution, follower binding, save, decoder and
resume paths. Ordering assertions observe the real admission boundary, not an
elapsed-time threshold. Test-only rejection is scoped to the caller thread and
does not introduce a production queue, retry policy or transport abstraction.

## Remaining evidence boundaries

The existing ten UPDATE controls cover unchanged/changed reporters, a payload
finishing a partial header transfer, a payload reassigning the header's last
witness, a witness retained by the reporter, same-sender target, ordinary
heartbeat, repeated observations of an existing replica, stale epochs and
partial/unknown/empty targets. Only the unchanged-reporter UPDATE is combined
with a held service writer here. Concurrent topology replacement while the
drain is blocked is not independently scheduled by a new test; the recursive
current-state read is checked in source.

The new failure control covers follower startup rejection after a successful
final role save. It does not newly inject every intermediate filesystem failure
or make the existing sequence of configuration saves crash-atomic. The runtime
fence is not persisted as a role rollback, and normal reopen uses the last
published configuration. Successful restore/resume observations do not claim
a complete process restart, bus connection, PSYNC or FULLRESYNC.

The separate normal TCP workflow prepared for this candidate exercises the
actual `open`/`bind`/`start` lifecycle and ordinary cluster contracts. Its source,
execution identity and result must be recorded separately after it runs.

Reply handling keeps its existing public error boundaries: local topology
changes return an internal error before mutation, broadcast propagates it,
and `manual_start` still discards its outer I/O result. Existing Pending failure
fencing can still apply. The rejected reply neither queues a later observation
nor guarantees background progress.

No throughput, P99, CPU, memory or reduced-feature claim follows from these
correctness controls. Integration into A's newer feature graph still requires
the separate capability boundaries and its own feature-matrix validation.
