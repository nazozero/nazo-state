# Independent finite history checks

`verify_histories.py` knows only the abstract specification: an array of exact
integer labels, one-label reads, and atomic exchanges of two positions. It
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
and ignored by the abstract oracle. A swap with `return: null` may be completed
or omitted, as required by linearizability of incomplete histories. Pending
reads must be omitted before export. This is a void-returning swap interface;
it does not check returned old labels or native value borrowing.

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
