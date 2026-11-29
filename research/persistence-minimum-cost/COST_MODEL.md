# Durability cost model and inherited boundaries

## Contract before optimization

A successful mutation is one logical transaction, not one buffer or syscall. Its
complete frame must be synchronized before its affected shard guards release
the new state. An interrupted unacknowledged transaction may survive in full or
be absent. A reported I/O error is uncertain, and the live handle stops serving
state until recovery. Whole valid records with bad checksums are corruption; only
an incomplete final record may be truncated. These are the main baseline rules,
not a weaker experimental mode.

The single append stream already gives recovery a total order. Frames queued
together have disjoint held shard sets, so their later publication order can
differ without changing results. Synchronizing a group does not make the group
one atomic transaction. Each frame retains its own length, complemented length,
CRC and operations. A read-only/all-Keep transaction does not enqueue a frame.

## Necessary work and removable work

For an arbitrary non-reconstructible state change, durable storage must retain
enough information to distinguish its recoverable outcome. This requires
encoding the changed data, or an equivalent deterministic command plus every
dependency needed to replay it. Arbitrary native Rust values cannot be persisted
by saving process pointers. A generic Serialize implementation is user code and
may fail; in the existing protocol it completes before a frame is appended, so
codec failure does not touch the WAL. This is an implementation choice, not a
universal requirement of every possible durable protocol. Calling it twice merely
to precompute a length is not a free optimization.

Given B independent ready transactions and one successful durable barrier of
cost S, the barrier service cost per transaction can be S/B, while each caller still waits
for the whole barrier before publication. Without another ready transaction,
no batching mechanism can divide this cost without adding waiting. S depends on
batch bytes, file extension, the storage stack and competing I/O; S/B is neither
a caller latency nor a CPU cost. Device
bandwidth, append serialization, checksum/encoding work and lock contention
remain additional bounds. This is a conditional engineering lower bound, not
a device-independent constant or a new asymptotic theorem.

Effective batch size is also bounded by the lock footprint: overlapping keys or
shards cannot queue concurrently while their guards protect publication. A hot
key can reduce B to one. Queueing behind a previous barrier, a second barrier
covering the caller, condition-variable wakeups and scheduling all contribute to
response tails. A syscall reduction does not remove these waits.

A WAL's two noncontiguous pieces do not require two syscalls or a concatenating
copy. Vectored I/O can submit header and payload together. Its byte count is not
a commit certificate: short writes must be completed, interruptions retried,
zero progress rejected, and the durable barrier retained. The proposed patch
changes only this submission cost. CRC still detects accidental corruption and
is not authentication.

No wall/monotonic conversion is needed to encode a nonexpiring Put or Delete.
TTL writes do require one consistent clock mapping for a transaction; running
visibility remains monotonic and downtime accounting uses an absolute wall
deadline. Removing these persistence-layer clock reads from other operations must not
change that rule. The core transaction still has its own monotonic visibility
instant; this is not a claim that non-TTL transactions read no clock at all.

A checkpoint must represent a consistent live state and safely replace recovery
evidence. The existing all-shards lock gives the snapshot that consistency. The
replacement file is synced, renamed, and its directory synced before future
acknowledgements. Removing a barrier, promoting an abandoned temporary file, or
releasing the snapshot locks without a separate consistency proof would weaken
the contract. Streaming encoding and background snapshots are separate designs,
not prerequisites for reducing the demonstrated append cost.

Recovery must read and validate every retained frame under the current schema.
Skipping obsolete typed payloads changes historical-corruption detection and is
not adopted. CPU, memory, startup latency and checkpoint pauses are measured
separately from steady-state mutation latency.

## Fixed inherited evidence

* Main: `306d40af3cbf2fa591ddc7735064078ce2000903`. Existing caller-driven group
  commit, exact transaction frames, explicit durable checkpoint replacement.
* F round seven: `ac8f72426d1563c524b933df5c50b9980f461033`, #42 / PR #46.
  Journal and committer blobs match main. Ordinary memory optimizations do not
  establish persistence acceleration. Its durable samples did not support P99.9.
* #7 / concurrency: `176f2823da04b5c55d5f4d38bcc2077657a9303b`.
  Sync-before-publication obligation and released-reservation counterexamples.
  No replacement durable protocol was implemented.
* #29: `286d1a54f1ae5d2bee0e42585e72e1dbc4adb9a0`. Full accepted-prefix
  recovery results do not establish recovery of arbitrary independent log ideals.
* #37: `1913b57fa0e561acf9b83e95c1f75e26e9434886`. TTL-only Renew/payload
  origin is a real prototype result, but its serial commit and lazy typed recovery
  differ from main. The entire prototype is not transplanted into this study.
* P: `8250e7456092ccb880f4ef38478255d44b47d9f5`; Q: `934fb464`.
  Preserve native ownership, existing lookup structure and synchronous lifecycle
  contracts. This branch confines changes to persistence so F can apply them
  independently of its active core changes.

## Sources

* [Baseline contract](../../docs/semantics.md) and
  [persistence review](../../docs/persistence-review.md).
* [Rust Write](https://doc.rust-lang.org/std/io/trait.Write.html) and
  [IoSlice](https://doc.rust-lang.org/std/io/struct.IoSlice.html): partial vectored
  writes and advancement.
* [Linux fsync/fdatasync manual](https://man7.org/linux/man-pages/man2/fsync.2.html):
  file synchronization, required metadata, error reporting and separate directory
  synchronization. A successful syscall still relies on the underlying stack
  honoring its documented durability contract.
