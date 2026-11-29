# Initial pre-freeze validator correction

The initial small correctness smoke completed its seven CLI executions, then
failed an author-written Python assertion that Direct HashMap would retain its
capacity on a full-capacity hit replacement. That assumption was wrong for the
pinned hashbrown 0.17.2. The underlying binary's value, Drop and requested-byte
balance assertions did not fail.

A diagnostic run of each relevant control observed:

| Control | Capacity before/after first hit | Hash calls for first hit |
|---|---:|---:|
| Direct HashMap | 56 / 112 | 57 (query + 56 residents) |
| Cached filter | 56 / 112 | 1 |
| Lazy cached | 56 / 56 | 1 |

The source confirms HashMap::insert uses find_or_find_insert_index, which can
reserve before locating an existing key. The existing controls unit test had
only compared Cached and Lazy; it had not claimed Direct was lazy.

The validator now expects Direct and Cached to grow, and writes compressed raw
CLI output before independent assertions. The initial invocation's raw output
was not retained because the old script wrote it only after all assertions;
this note preserves the failure and the diagnostic observations. No timings or
performance campaign occurred. The old key/owned-value shapes were subsequently
aligned to the timing harness before the accepted smoke and source freeze.
