# Session F: locate the pending replication backlog suffix

Parent product: `b266f875110e982443b9a03512973e52739253b2`.
This is an independent candidate. Publication initially records source review,
rustfmt and whitespace checks only; actual correctness and performance results
must be attached by exact commit after execution.

## One algorithm change

The downstream sender previously visited every retained history frame on each
pass and filtered out frames whose end offset was already sent. Nonempty append
places a frame at the current byte offset and advances it by its length.
Retention removes only a prefix. Omitted publications and identity reset clear
the deque before beginning a new retained prefix. Thus logical frame end offsets
are strictly increasing in the existing representable i64 offset domain.

A private `State::backlog_after` uses `VecDeque::partition_point` to find the
first frame whose end is beyond the connection's current offset, then visits
the logical suffix. Physical ring wrap does not change this order. There is no
retained index, additional state, cache, synchronization object or thread.

The exact front-overrun error, stop-after filter, try-lock/WouldBlock/poison
behavior, Arc clone ownership, unlock-before-write order, frame clipping,
outgoing bytes, ACK validation and feedback remain unchanged. This does not
change the 1 MiB backlog policy, large-frame exception, PSYNC/WAIT semantics,
storage representation or durability contract. Existing i64 overflow behavior
is not redesigned.

Only repeated inspection of already-sent frames changes, from a linear prefix
walk to a logarithmic boundary lookup. When most frames still need sending,
the binary lookup is additional work; actual full-service results must retain
that risk and ordinary inactive/standalone controls. No throughput or tail
improvement follows from the complexity argument alone.

## Meaningful correctness coverage

The seven new `replication::primary::backlog_tests` exercise:

- Empty histories and every small frame/byte/limit boundary against the exact
  original linear selection oracle, including Arc allocation identity.
- Real append eviction and an explicitly observed physically wrapped deque.
- Retention of an oversized single frame and selected Arc lifetime after
  its original history entry is evicted.
- Actual reset and omitted-publication gaps, preserving ordered-effect policy.
- Full-width offsets reaching i64::MAX without overflow.
- The real loopback sender starting inside a frame, clipping at a fixed end,
  receiving a legitimate ACK and sending no later append.
- The unchanged rejection of an evicted prefix before any send/ACK.

No execution is claimed here at initial publication. The existing primary,
follower, connection-local WAIT, partial/full attachment and failover contracts
retain their own exact-source coverage. This change needs its own source CI;
unrelated earlier F CI does not replace it.

## Planned complete-service experiment

The separate research driver must compare both full-feature immutable product
builds with real Nazo primary and follower processes. Complete cycles include
the same writer connection's required WAIT, and CPU/memory include both sides.
Standalone controls remain present. It must retain all AA failures, reconnect
or backlog-overrun events, negative pairs and low-sample limits; no product
backlog enlargement or benchmark-only path is allowed.

The effects payload-to-atomic copy, follower input-buffer movement and
sender/WAIT polling are separate hypotheses and are not part of this delta.
