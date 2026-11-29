# Minimum necessary work under the current API

The acceptance objective is actual complete-path cost, not originality. These
are obligations under the stated contract, not universal lower bounds on CPU
instructions or a proof that any current implementation is optimal.

## A paid operation, not a data structure in isolation

For a fresh successful read, account for key observation/hash, shard routing,
read admission, candidate location, exact key validation, finite-deadline time
observation, callback access and release. A negative read can omit native value
and deadline access when the dictionary proves absence. A prepared query can
reuse an already paid hash and a validated positive candidate, but its initial
construction and later invalidation remain separate operations.

Equal keys must have equal hashes under the API premise. Unequal keys may have
identical complete hashes, so a fingerprint, bucket number or cached full hash
alone is not exact identity. Arbitrary hash collisions prevent a general
constant worst-case dictionary guarantee. Hash caching can remove repeated key
traversal; the cache itself is state and must be maintained and accessed. Its
value depends on key size and reuse, as the new Q evidence also demonstrates.

The native callback holds a guard until its last use. A numeric coordinate
cannot replace that permission. Current-key semantics permit an equal key's
new incarnation; they do not require permanent value addresses, whole-state
snapshots, a global expected-View CAS, or indefinite reader ownership. Those
stronger contracts must not be imposed on ordinary operations by default.

## Expiry information cannot be manufactured by routing

Key/hash/placement may be identical while another resident's independent TTL
changes whether a group contains due work. FOUNDATIONS.md gives the explicit
two-state counterexample. Consequently, arbitrary expiry evidence cannot be
derived from a key hash alone. It must either be observed in native state or be
represented by a maintained certificate whose maintenance is charged.

Baseline already shares one key hash between shard selection and Swiss-table
probing. Its found native Record supplies the exact key/value/deadline. The
grouped control shares that same hash with logical expiry membership, but adds
a group-table address dependency and lower-bound state. The four-slot direct
control shares a physical destination with its gate, but expands the native
cell stride. Neither algebraically shared routing nor neighboring fields prove
that the CPU executed only one load or incurred only one memory transaction.

No-TTL hits avoid a clock call. Exact current-time finite TTL cannot in general
use an arbitrarily stale cached time without weakening the exclusive-deadline
contract. A declared-key transaction can use one observation time after acquiring
all affected guards. Sampling before a potentially blocking admission is a
different operation and needs a separate proof. No TTL quantization or extra
lateness is introduced by these controls.

## One necessary fact, several charged representations

Native-Instant bounds obey `L_g <= deadline(x)` for each finite-deadline
resident x in group g. Encoded four-slot bounds instead obey
`L_g <= phi_anchor(deadline(x))` in their encoded domain; these are different
units. Native `None` and the encoded top value respectively represent infinity
for no finite deadline. Shortening/insertion lowers the relevant bound.
Departure or extension need not repair it upward.
An exact due scan reconstructs the survivor minimum. If a native move changes
membership, the receiving bound must incorporate sound incoming evidence.

An ordinary Swiss rehash can move buckets internally. Grouping by immutable
hash bits makes those moves remain in the same logical expiry group, so the
grouped control needs no observer for each internal bucket move. Global group
count changes are visible and rebuild the bounds. This is the reason for the
conventional control, not a novelty claim. It trades an additional level of
location for a simpler membership invariant. The complete measurements decide
whether that trade is useful.

General source-envelope transport remains optional theory. It may avoid native
deadline interpretation, but imprecise transported bounds can multiply later
scans. Do not adopt it merely to unify routing and TTL. Likewise, no additional
epoch, owner directory, negative cache, or adaptive representation is added
without a specific removed complete-path cost and a matching adversarial test.

## Movement and native death are part of the operation

Every created native object has exactly one destruction/owning-return obligation.
The measured lifecycle includes both growing batches, removing every object,
destroying each returned value, then releasing empty retained containers. The
census records actual allocation requests and GNU usable blocks, separately
from RSS and reported container capacity.

An inline representation deletes an owner pointer and per-owner allocation.
It can also move large native values on growth and retain their whole vacant
slots after deletion. A Box pays allocation/indirection but can move only its
pointer and release each removed body promptly. A Vec payload moves its small
owner header while keeping its allocation. Value shape therefore changes which
work is necessary; there is no representation-independent claim that removing
one pointer minimizes total cost.

## Existing configuration is a necessary strong control

Baseline's existing default is 256 shards. C2 fixes 16 shards across native
implementations to compare their representations under the same guard count;
that is not the production default. C3 checks 64/256/1024 native shards and
the fixed 256-shard byte configuration using unchanged binaries. A full sweep
visits every configured shard. No unprocessed due work is moved outside the
timed cycle to make larger shard counts look cheap.

With uniform occupancy and one due resident, a coarse full-sweep model is
`a*S + b*N/S + c`: more shards reduce resident inspection but increase guard
admissions. Its interior stationary point is `sqrt(b*N/a)` for positive a,b.
This model predicts a tradeoff, not actual constants, a global optimum, or
tail latency. All tested sizes and adverse observations remain visible.

The current evidence supports preserving ordinary Baseline, treating compact
sparse expiry and prepared hints as conditional candidates, and rejecting a
universal replacement claim. The next implementation change must remove a
specific observed cost with the smallest correct change; it need not introduce
a new mathematical construction.
