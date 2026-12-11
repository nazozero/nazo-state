# Session F — Sentinel Monitor incarnation

Base: `4b416d3c74691510a3a2bec69d119de93d9d2979` from `publish-f`.
This bundle contains sparse copies only. It does not modify a root-owned
worktree, create a full checkout, compile Rust, run tests, or start servers.

Apply `common-tests.patch` to the base for the parent arm. Apply the same patch,
then `candidate.patch`, for the candidate arm. `complete.patch` is their combined
base-to-candidate diff. `base/`, `before/`, and `after/` retain the exact touched
source files. The new oracle file is byte-identical in both arms.

## Common patch: neutral production boundaries and two oracles

The common refactor preserves the original work and ordering:

- `Worker::round` is extracted from `start`; `start` calls it unchanged after
  taking its normal State snapshot. Name-keyed peer maps and ask times become
  one Group. No incarnation or ownership fence exists in the parent arm.
- `Group::node_peer` is the actual cache lookup used by polling and the tests.
- PING/INFO I/O and the existing application block become `observe_node` and
  `apply_node_observation`. `poll_node` invokes both in the original order.
- Quorum I/O and its existing application block become `observe_quorum` and
  `apply_quorum_observation`; the real `check_quorum` invokes both.
- Internal subscription HELLO and publication have owner-aware entry signatures
  that are deliberately inert in the parent arm. They still call the same
  current behavior there. Existing timeout tests retain test-only convenience
  wrappers for current-state `advance` and `hello_message`.

These boundaries let an oracle finish real I/O, run real public REMOVE/MONITOR/
SET commands, and then call the same production applier. Management fsync is
never squeezed into a 20–200 ms socket read timeout. Tests do not fabricate a
Peer, write its timers/authentication, construct an observation, or hand-write
a replacement cache implementation.

The two exact test names are:

```text
sentinel::monitor::incarnation_tests::stale_node_quorum_and_subscription_results_cannot_enter_readded_monitor
sentinel::monitor::incarnation_tests::remove_readd_between_snapshots_replaces_same_auth_peers_and_timers
```

The first uses actual loopback command/subscription transports and a separate
controlled Sentinel peer. Its six stale-work checks are aggregated, so the
parent log records all observed outcomes before the final assertion:

1. Old authenticated/renamed INFO cannot populate new health, raw INFO, replica
   discovery or persisted replica state.
2. An old owner cannot obtain a new owner's HELLO to publish over its old peer.
3. An actual old quorum response cannot populate a newly reannounced peer under
   the replacement Monitor.
4. An old group cannot reread the replacement Monitor and issue a fresh quorum
   RPC in its name.
5. A decoded old subscription frame cannot change a replacement source owner.
6. Existing cross-name HELLO routing cannot change a replacement payload target
   while the subscription source owner stays alive.

Controls exercise a current-owner node observation and quorum response,
unchanged external PUBLISH HELLO behavior, and live cross-name subscription
routing. Serialization checks require the process-local fields to be absent.

The second runs the real production Worker against two monitor names sharing
one endpoint. REMOVE and re-add happen without any intermediate worker round.
The recreated name has **identical auth, command renames, address and name**;
only its Monitor lifetime changes. It must acquire a fresh connection pair and
initial INFO, close the removed pair, retain the other monitor's exact socket
IDs, reuse stable pairs for later rounds, and shrink all groups when removed.

Expected parent failure markers (hypotheses until actually executed):

```text
stale lifecycle observations crossed ownership
same-auth REMOVE/re-add reused the removed owner's transport or timers
```

Additional per-check lines start with `incarnation oracle:`; the cache oracle
prints `same-auth ABA:` with actual accepted/active/closed connection IDs.
Normal-control or transport failures are infrastructure/fixture failures and
must not be counted as the intended parent counterexample.

## Candidate delta: one process-local u64 identity

`State` allocates each new Monitor identity with checked addition while held
exclusively. Exhaustion rejects creation; REMOVE and save failure never rewind
the counter. `open` assigns identities to every recovered Master before
starting monitoring. Both fields use `serde(skip)`: no disk or wire format is
changed. This avoids per-round Arc identity cloning and reference-count traffic.

Each name owns one Group with incarnation, peers and ask timer. On a changed
identity the whole group is replaced. Pruning checks live name/identity pairs;
there is no historical-generation cache or per-tick owner-map allocation.

The production fences cover:

- poll result application before health/INFO/replica/event/save changes;
- quorum's fresh-state entry and its final result application;
- internal HELLO publication before reading a live Master for an old group;
- internal subscription application before any epoch or topology mutation,
  checking both source owner and payload target against the existing round's
  State snapshot, under the final state lock;
- advance's fresh-state entry, abort/promotion application and finalization.

External `PUBLISH __sentinel__:hello` continues through the same parser/apply
path without a local transport owner. Existing cross-name routing is preserved;
no additional field is added to network messages. The generation is not an
election epoch and does not change on ordinary topology or configuration edits.

Already-issued old I/O may finish. This change does **not** promise that REMOVE
returns only after every old network write has been cancelled. The guarantee is
that old work cannot acquire the replacement Monitor's ownership, install its
observations there, or reuse its old cache as the new lifetime. This is scoped to
REMOVE/MONITOR identity, not a general SET/RESET configuration-revision design.

## Validation and remote execution

`manifest.json` and the static logs bind the final patch hashes, exact test names,
source hashes, rustfmt checks and apply reconstruction. These are preparation
checks only. No Rust compilation or runtime pass has been claimed.

For each frozen remote arm, list the exact tests before running them and require
two actual executions. The ordinary Cargo command shape is:

```bash
cargo +1.100.0 test -p nazo-state-server --lib --all-features --locked \
  sentinel::monitor::incarnation_tests -- --nocapture --test-threads=1
```

The fixture uses child-process isolation for the global Sentinel CONFIG, as the
existing Sentinel tests do. All endpoints are disposable loopback listeners.
The loopback server registers a subscription before acknowledging it while
holding the broadcast mutex, preventing a successful SUBSCRIBE/broadcast race
from masquerading as a missing production observation.

Existing timeout/transition/peer-identity tests should remain controls in the
remote candidate experiment. Stale `advance` application guards and startup
identity initialization have been reviewed statically; the two new oracles do
not independently force every failover phase or every recovery initialization
branch. No broader distributed convergence claim follows from this bundle.

The CI harness runs the two new exact-name oracles and eight inherited timeout/transition/name-isolation controls separately on both arms. It then runs the complete candidate library. Each expected parent failure must exit 101, actually execute exactly one test, and contain the specific marker. An external timeout or a compilation/transport/control failure is never accepted as the counterexample. This is an O0 correctness experiment, not a performance build.
