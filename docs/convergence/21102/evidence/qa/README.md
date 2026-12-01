# 21102 bounded native writes — correctness receipts

Run `run.py` against a clean candidate checkout with Rust 1.100.0 and the pinned dependency cache. Use a writable ext4 directory for real WAL and process-recovery cases. The altered implementation is exercised through its public `Store` / `DurableStore` APIs. No service process or protocol benchmark is involved.

```sh
python3 run.py --mode all --source /clean/frozen-source --sha FULL_SOURCE_SHA \
  --fixture-repo /checkout/containing/284f1bad --data-root /path/on/ext4 --out /new/receipts
```

The inherited inputs are the candidate's `tests/owned_many.rs`, `tests/owned_many_durable.rs`, its WAL syscall probe and driver, and two unmodified Rust consumers from evidence commit `284f1bad69a230b2be27b42e7272f3d406a1f60e`. Its equality-unwind consumer panics while looking up a second resident key after finding the first and verifies both original values, deadlines and independent readers during both input-key destructors. Its snapshot consumer uses one true same-shard case and a positively witnessed different-shard key pair for a separate durable concurrency check. The original native private batch tests also cover rollback of expired residents and destructor/guard ordering.

Two evidence-only consumers target the changed implementation.

* `duplicate_model.rs` enumerates all 364 sequences of zero through five positions over three fully colliding keys and all eight initial resident subsets. A fourth colliding key always stays present and is never submitted. The sequential model checks the last value at each key, resident count and the exact distinct-live removal count both after replacement and directly from each starting subset. This yields 2,912 cases, 2,912 replacements and 5,824 removals.
* `large_owned.rs` uses non-Clone native keys and values with 16 KiB or 64 KiB physically inline arrays, an ID, a content check and a destructor count. Inputs are fully constructed on the calling thread. The bounded-stack worker receives only four owned Vec handles, then inserts, overwrites, sends a duplicate-only batch, checks final values and physically removes the keys. Budget is held constant across widths 1, 2, 3, 4, 5, 8, 31, 63 and 64. Subprocesses isolate individual stack outcomes. The reference revision is exercised with the identical matrix and same compact debug/release profiles. Stack sizes are controlled probe conditions, not universal supported minima for arbitrary key types or callers.

The fault driver executes both actual batch operations at six real WAL software boundaries each. The receipt also reports whether each complete and each partial file matches the corresponding hash, length and parse accounting in the published 21001 observation, before and after reopening. EIO/ENOSPC are injected into the owned child; SIGKILL is sent by a parent. The checks do not establish backing-device power-loss behavior or expand the generic exclusive-owner recovery contract.
