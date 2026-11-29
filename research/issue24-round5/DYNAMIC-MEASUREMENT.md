# R5 dynamic-native measurement contract

R4a `776823096460a516dda7bf772a87530c858134ce` passed all four new native
tests, formatting, strict all-target Clippy and release compilation. A
generic borrow type-inference failure in R4 is retained separately; it ran
no tests and was fixed by explicitly borrowing V from Box<V>. Old scalar
source/evidence and its completed matrix are unchanged.

The separate executable hash is
`efd003f0f3ab7ff550190e04906436e5ecf608883000be1425b5b39dfd393805`.
Only this exact new binary is eligible for the following one execution:

```sh
python3 research/issue24-round5/scripts/run_dynamic_matrix.py
```

The matrix has **80 throughput rows**: eight configurations, two variants,
five seeds (11,23,37,51,79) in deterministic randomized order. Each trace
contains 16,384 complete native operations. Configuration tuples below are
`(rows,columns,initial_exception_degree,point_probability,churn_probability)`:

```
(64,64,0,20,30), (64,64,1,20,30), (64,256,1,20,30),
(64,256,8,20,30), (64,256,64,20,30), (64,256,1,100,0),
(64,256,1,20,70), (64,256,1,20,0)
```

Four selected cases have separate latency passes: 64x256 degree1 with 20/30,
degree64 with 20/30, pure point 100/0, and heavy churn20/70. Two variants,
three seeds and 65,536 observations each give **24 latency rows** and
**1,572,864 latency observations**, retained as per-run aggregate quantiles.
No old matrix is rerun, no outlier is dropped and no raw latency vectors
or binary files enter the repository. Each process has a 60-second limit.

One operation includes its mutation, one exact-key read (possibly missing),
and one column read. Insertion allocates its native payload and membership;
removal consumes/drops the returned payload. Hashing, full-key equality,
current exception discovery, BTree update, allocation/deallocation and
reclassification are charged inside the timed operation. Both variants use
the same deterministic hash policy and native record layout. The eager peer
already uses row tags and actual affected-column membership.

The initial exception degree is not a steady-state promise. The bounded
churn pool and relabel anchors are disclosed in `dynamic/README.md`; exact
request counts and independently reconstructed initial/maximum/final
exceptions are emitted per run. The maximum-degree case is an intentional
counterexample to treating the current reference as uniformly good.

Correctness tests used an independent literal map. Timing computes expected
observations with the source-validated eager peer outside timing and checks
every final key/label/metadata/payload ID/column. This runner also compares
all matched digests, mutation counts and exception statistics across the
two variants. All matched inputs are fixed by shape, probabilities and seed.

Source and binary hashes are checked against successful gates and before/
after execution. Logical affinity is verified. The preceding actual cycles
probe and its hash are referenced explicitly; no new PMU measurements are
claimed. Physical exclusivity is not established. Latencies include clock
overhead. Setup is measured from an existing input list, and full teardown
is excluded; input/expected state/trace remain resident. Container counts
and type sizes do not constitute RSS/PSS or full BTree/allocator byte totals.

Outputs are `evidence/dynamic-matrix.jsonl`, its provenance and
`evidence/dynamic-summary.json`. Successful completion of this restricted
native-key path is a transfer result, not general-purpose engine, concurrent
publication, durable transaction or TTL performance evidence.
