# Independent finite history checks

`verify_histories.py` knows only the abstract specification: an array of exact
integer labels, one-label reads, atomic exchanges of two positions, and direct
single-position replacements. It
enumerates sequential histories compatible with response-before-invocation
order. Candidate edge encodings, residuals, generations, publication points,
and reported costs are not part of this oracle. Successful finite histories
are evidence for those histories, not an arbitrary-execution theorem or a
weak-memory model check.

`controls.py` independently reconstructs the smallest parent witnesses and
adds paused-read, ABA, multi-label, and multiwriter controls. It imports the
abstract oracle, but no candidate implementation or inherited verifier. Its
oracle cross-check uses factorial enumeration on 810 complete three-operation
histories, plus separate pending-write controls. Source hashes are retained in
`controls.json`.

## Interface

One JSON object per line:

```json
{"name":"example","initial":[1,2,3],"operations":[{"id":"w","kind":"swap","a":0,"b":2,"call":0,"return":9},{"id":"r","kind":"read","vertex":1,"result":2,"call":3,"return":4}]}
```

Invocation and response indices are distinct unsigned integers; every completed
operation has `call < return`. Additional trace or cost fields are permitted
and ignored by the abstract oracle. A swap or replacement with `return: null` may be completed
or omitted, as required by linearizability of incomplete histories. Pending
reads must be omitted before export. This is a void-returning swap interface;
it does not check returned old labels or native value borrowing.

A replacement operation has
`{"id":"w","kind":"replace","vertex":0,"new_value":4,"call":1,"return":5}`.
Its sole abstract effect is `state[0]=4`; there is no fixed-XOR constraint in
this specification. Balanced-prototype replacement histories export only the
visible coordinates: internal vertex v>=1 maps to exported index v-1. The
hidden balancing word is absent from these histories. `replace_controls.py`
independently compares the new oracle branch to factorial enumeration on 810
small histories, with additional pending-write and no-op controls.

The default history bound is 16 operations. Raising it is an explicit search
budget choice, not a way to reinterpret a timeout as a negative verdict.

```sh
python3 research/local-residual-publication/checker/controls.py \
  --out /tmp/issue25-controls.json
python3 research/local-residual-publication/checker/verify_histories.py \
  /tmp/candidate-histories.jsonl --summary-only \
  --out /tmp/issue25-history-results.json
```

The CLI fails on an empty input, malformed history, exceeded operation bound,
or unexpected result. Use `--expect-invalid` only for a file consisting wholly
of negative controls. Each successful history includes a sequential witness;
each invalid history is exhausted within the recorded finite state space.

The complete engine gates—arbitrary native values, borrowing, exact TTL,
FnOnce, panic staging, dynamic membership, and sync-before-publication—remain
separate from this scalar label specification.

## Independent SC model and boundary cleanup

`explore_sc.py` independently simulates packed edge words as tuples
`(base, delta, generation)` and a monotone committed frontier. One tuple read
or replacement is one atomic action; its components are never split. The
model covers a fixed writer action sequence and one reader performing one or
two sequential single-label queries. Writer schedules and every reader load
interleaving are explored by a finite state graph. Equal protocol states with
equal observable operation histories are merged. The reported number of
states is therefore not a count of all syntactically distinct schedules.

Each completed observable history is checked by the separate direct-array
oracle. The model does not grant its own commit point to that oracle. Retry
states retain the original read invocation. A mismatching validation retries
immediately; an implementation that finishes unused validation loads first is
covered by allowing it to pause before the next attempt. Those extra loads
must still be charged by the implementation's own cost counters.

`algebra_sweep.py` checks every visible install, commit, and cleanup image
against direct expected arrays over all endpoint-pair sequences up to its
explicit depth. It separately verifies the claimed quiescent read cost. Its
`checked_images` includes both post-store inspections and quiescent inspections
of the same state, and must not be presented as a hardware store count.
Its two scope controls distinguish a missing witness that incurs extra reads
from a forbidden abort-format reuse that produces a wrong answer.

Save the exact source checkpoint before a larger run. These bounded commands
have no original researcher or benchmark dependency:

```sh
timeout 60s python3 research/local-residual-publication/checker/explore_sc.py \
  --out /tmp/issue25-sc.json
timeout 60s python3 research/local-residual-publication/checker/algebra_sweep.py \
  --min-n 3 --max-n 9 --depth 3 --out /tmp/issue25-algebra.json
```

The SC explorer has a default cap of 250,000 states per case; a cap hit is
reported as incomplete, not as a refutation. The algebra sweep updates a
partial receipt after each completed `(n, ordering)` case. A timeout leaves
`complete: false`. Source hashes identify every accepted run; an older receipt
can legitimately name an earlier source version retained in Git history.

## Publication through a data edge

`explore_anchor.py` is a separate model without a global publication counter.
The designated last path edge is both ordinary encoded data and the phase
witness. The model includes a captured incident anchor, an additional remote
anchor read, later repairs that reuse an anchor edge, and a paused reader's
validation. Its negative controls publish the anchor prematurely or remove
validation. The frozen eight-case receipt is `sc-anchor.json`.

`anchor_controls.py` adds two precise failures: sampling a remote anchor after
edge validation, and wrapping generations modulo two. Its optional finite
sweep covers every endpoint-pair sequence of lengths one and two on n=3..7,
using direct logical arrays to check scalar answers at each action. It reuses
the anchor model's decoder; this is supplementary coverage, not a separately
implemented second anchor decoder.

```sh
timeout 60s python3 research/local-residual-publication/checker/explore_anchor.py \
  --out /tmp/issue25-anchor-sc.json
timeout 60s python3 research/local-residual-publication/checker/anchor_controls.py \
  --out /tmp/issue25-anchor-controls.json
```

## Narrow concurrent writer construction

`multiwriter_sc.py` explores two explicitly prepared swaps with disjoint
physical edge ownership and disjoint logical endpoint domains. Each owner has
its own generation; equal generation numbers from different owners are kept
separate. The immutable owner map is an explicit charged input.

The n=4 star case checks two consecutive queries while both writers proceed.
The n=9 case has two anchors outside the root query's incident edges and
records whether a completed read actually sampled both. Prepared deltas are
part of the input; this model does not implement how a general writer safely
obtains its operands or reserves changing ownership. The abstract oracle
knows none of those color or anchor rules and checks each full history against
atomic exchanges of the original logical labels.

```sh
timeout 60s python3 research/local-residual-publication/checker/multiwriter_sc.py \
  --out /tmp/issue25-multiwriter-sc.json
```

The erased-owner negative control intentionally combines unrelated generation
numbers and must fail. The separate stale-delta control in `controls.json`
shows why disjoint physical edges alone do not admit concurrent swaps sharing
a logical endpoint. Neither a positive finite multiwriter model nor a source
counter reading `rmw: 0` establishes a general lock-free engine or absence of
hardware synchronization instructions generated for sequentially consistent
stores.

## Accepted local-seal extension

`local_seal.py` independently decodes only local base/delta/generation/seal
fields. Its accepted C8 run has 3,388 request prefixes and 30,147 visible label
checks for fixed initial states on n3..9, replacement values 0..3 and depth 2.
Its two separate positive SC fixtures exhaust 3,364 states / 495 abstract
histories. No-validation and seal-first mutations produce counterexamples;
their negative state spaces are not exhausted. Constant controls retain seal
erasure, hidden-root misuse, unsupported visible swap and modulo-two wrap.
See `../results/local-seal.json` for exact fixtures and traces.

`planes_algebra.py` checks n6/two fixed owner domains, coherent images after
all 960 order-preserving merges of the two writer store sequences, the
owner-only decoder, foreign zero contributions and permanent absent slots.
This is 3,840 coherent images, not a concurrent-reader history explorer or a
Rust multiwriter implementation. Metadata for sparse addressing is excluded
from its slot counts and must be charged in a subsequent implementation.

`lifetime_algebra.py` checks the 15 exact multisets of at most two handles from
four codes in F5, including duplicate roots and exact factor division. It
checks arithmetic only: no native references, acquisition protocol or reclamation.

The seal Rust harness exports visible zero-based indices directly. Its 80 actual
histories include 16 threaded cases and are accepted by the same direct-array
replacement specification. Complete exact history inputs, including earlier
accepted actual-thread observations, are compressed in
`../results/history-inputs/`; `../results/history-archive.json` records their
source and uncompressed hashes. C5/C6 repetitions are not additional scenarios.
The latest source-bound acceptance manifest is
`../results/verification-manifest.json`; replay instructions are in `../README.md`.

## Accepted fixed pair/group extension

`paired_chords.py` and `group_cell.py` are standalone coherent-state controls
for the C10 mathematical extension. The accepted Rust tree code is unchanged.
The first checks 1,062 mixed single/pair request prefixes on n5/n6, including
old chord terms, missing-footprint and early-seal controls. The second compares
cut formulas, independent route encoding and exact candidate supports for
1,088 two-bit group delta vectors /3,264 nonzero parameters on n6/n9, then
checks the selected split states and one four-operation mixed sequence.

Both scripts have explicit 10-second /20,000-image budgets. See
`../results/group-verification-manifest.json`, `paired-chords.json` and
`group-cell.json` for source binding and outcomes. Their bounds are not reader
SC exploration, 16-bit exhaustive coverage or native/Rust group publication.
The one-group nonzero-mode formula is a restricted-family optimum: its saved
single-change control costs3 in that family while an ordinary single uses1.
