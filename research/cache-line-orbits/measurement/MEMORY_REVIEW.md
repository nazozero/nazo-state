# Independent source review of the memory lifecycle experiment

Reviewed source: `prototype/src/bin/memory_lifecycle.rs`, SHA256
`68e096828891e70889d36d1fd3cfe92f53fd7c4573bbc1cbca5609c6a8a3ce13`.
This is a source review, not an additional timing run or a measurement of peak
allocation. The review leaves the frozen benchmark/runtime unchanged.

## Accepted accounting and semantics

- Exactly one map is run per process. The static created/dropped counters need
  no reset in that scope. The non-Clone payload is exactly 32 bytes and increments
  a counter in Drop; no equivalent Copy/Clone substitute is used.
- Keys are allocated only when inserted. Lookups reconstruct the full bytes in
  a bounded 256-byte stack buffer, so no retained duplicate key trace is charged
  to one structure but absent from another.
- The key length function covers 16..=256 bytes. Its second-generation offset
  is nonzero modulo 241, so every reinserted even-id key changes length. The last
  16 bytes preserve exact generation and id, rather than treating a fingerprint
  as identity.
- Inserting n records creates n values. Removing even ids drops ceil(n/2)
  values and leaves floor(n/2), including odd-n cases. Reinsert creates another
  ceil(n/2) values. At final drop, created and dropped counts must match.
- Requested key bytes are accumulated from actual inserted slice lengths and
  subtracted on removal. Candidate node bytes come from the fixture's actual
  `size_of<Node<Key, Payload>>`; boxed hashbrown reports its directory's
  `allocation_size()` plus `len * size_of<Payload>`. Thus key fat pointers are
  not accidentally omitted or double-counted as key buffer allocations.
- Both sides support exact borrowed key queries, owned removal returns and
  stable surviving payload addresses. Hashbrown replacement reuses the
  existing Box. The address witnesses for deleted objects are replaced only
  after reinsertion; the program does not assert that removal/reinsertion
  preserves the lifetime or address of the deleted object.
- Shrinking and reinserting verify every surviving native address and every
  payload id/generation, as well as absence of old generation keys. This is
  stronger than checking only cardinality or an aggregate checksum.
- The checker vector and reusable proc-read buffer remain alive in both the
  baseline and post-drop rows. The latest source explicitly writes through
  `black_box(address)` before the baseline, addressing the earlier concern
  that an overwritten initial fill could be optimized away.
- `/proc/self/smaps_rollup` missing fields remain absent. In particular,
  `Private_Dirty` and `Anonymous` are not renamed as private anonymous memory.

No remaining source-level correctness or same-operation fairness defect was
identified in this reviewed version.

## Interpretation boundaries

1. **Post-stage live footprint is not peak footprint.** Rehash/shrink can
   temporarily retain the old directory, new directory and a staged hash
   vector together. Rows sampled after the operation returns do not observe
   that peak. The current program must not support a peak-memory claim.
2. **Requested payload is not allocator consumption.** Size classes, allocator
   headers/free lists, page rounding, retained arenas and temporary allocations
   are outside the requested-live sum. RSS minus that sum is not an exact
   fragmentation metric. Post-drop RSS does not mean native map values remain
   live when all Drop counters have matched.
3. **Implementation costs remain visible.** The generic LineMap node retains
   deadline/next fields even when this workload uses no TTL or hash-collision
   chain. Boxed hashbrown has a different layout. This is a fair comparison of
   the stated operations and stable payload semantics, but their memory
   difference cannot be attributed solely to the orbit encoding. Orbit,
   explicit and residue controls isolate that fixture's representation costs.
4. **Process readings are environmental observations.** Code pages, allocator
   initialization, ASLR, shared-page accounting and host activity can affect
   them. The experiment does not establish an allocator-independent ranking.
5. **An executed lifecycle is a scoped test.** It exercises one varying-size
   delete/shrink/reinsert history. It does not prove that all possible churn
   sequences have bounded allocator fragmentation or bounded peak memory.

The source and its comments already distinguish requested live bytes,
process memory and allocator retention. The explicit peak-memory boundary
above should accompany any report derived from these rows.
