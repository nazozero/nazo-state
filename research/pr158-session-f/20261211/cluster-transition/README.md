# Session F: serialize background topology publication with service admission

This independent candidate is based on `4b416d3c74691510a3a2bec69d119de93d9d2979`.
It continues the previously sealed, source-only demotion design. The initial
checkpoint has source/format review only; its own CI must complete before it
is accepted. No old-failure reproduction or local compiler/performance run was
performed during this continuation.

## Product changes

- A background topology observation that changes locally served or imported
  routes releases Cluster state before acquiring the existing Registry control
  owner. It closes admission, drains admitted activities without holding state,
  history, apply or storage guards, then reparses and rechecks the observation
  against current state. Ordinary unchanged heartbeats and remote-only changes
  retain their existing non-draining path.
- The transition uses the existing Exclusive release/wake rules. CLIENT PAUSE
  state and failover/shutdown generations are not overwritten. Follower configure
  does not implicitly reenter admission; direct/EXEC role changes retain their
  current explicit ownership.
- An outer RoutingPublication owner fences an incomplete drained publication
  on an error or unwind, before Exclusive reopens admission. The inner state
  guard is always dropped first. Fence cleanup recovers the poisoned state lock
  only to set its fence; it does not clear poisoning or promise general panic
  recovery for unrelated Registry locks.
- Synchronous replies cannot wait for the Exclusive/history held by their own
  caller. If such a reply changes local routes, it returns an internal error
  before any shared mutation. The old proposed `can_reobserve` shortcut was
  removed: membership of the current 128-target snapshot did not reserve a
  future background observation. There is no new queue, retry thread, or claim
  of eventual observation. Ordinary heartbeat, vote and manual-pause replies
  remain usable in the existing control context.
- Bus managers start only after runtime and follower callbacks are installed.
  Both wait for activation; a failed second manager spawn cancels and joins the
  first manager before returning. A failed bind revokes an already-started
  follower before releasing the failed runtime.

## Candidate regression scope

The `cluster::bus::demotion_tests` module contains eleven normal local controls:
admitted writes with/without history, UPDATE admission order, unchanged and
remote-only topology, synchronous Pending reply rejection, stable heartbeat
and vote replies, manual-pause offset, interrupted publication fencing,
transport rejection and listener release after either manager spawn failure.

Fixtures use normal packets and private loopback listeners. They exercise the
real Registry, accept, configure and local storage paths. This is controlled
in-process service scheduling, not a claim of complete TCP replication or
FULLRESYNC coverage. Existing direct/EXEC REPLICAOF, ordinary read, TAKEOVER and
Pending tests remain in the ordinary workspace CI.

## Boundaries for integration

UPDATE's final successor selection is a separate candidate; its known final
role gap is not claimed fixed by admission ordering. The existing intermediate
configuration save points and normal accept-manager shutdown lifetime are not
redesigned here. The synchronous internal error propagates from broadcast,
while the existing `manual_start` outer wrapper still discards its I/O result;
the existing Pending failure fence can therefore still apply. This is not a
claim that every public control command newly reports the internal error.

When A integrates into the newer feature graph, `background_transition`, its
`std::io` import, `with_service_transition`, and the service Weak owner belong to
the actual Cluster capability. The frozen 4b base has no such feature selector;
its CI cannot substitute for A's reduced-feature integration checks.

No throughput, P99, CPU or memory benefit is inferred from this correctness
candidate. The separate health and capability-cost measurements keep their
own source identities and negative observations.
