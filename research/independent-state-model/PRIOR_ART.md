# Primary-source prior art and claim audit

Accessed 2026-11-29 (Asia/Shanghai). This audit excludes all other parallel
nazo-state research tracks. Absence of a search hit is not proof of novelty.

| Source | Established result/mechanism | Consequence for this research |
|---|---|---|
| [Dynamic Perfect Hashing, 1994](https://epubs.siam.org/doi/10.1137/S0097539791194094) | Randomized constant-time dictionary bounds under its model | Asymptotic O(1) alone says little about physical probes or tail cost |
| [Revised/verified SCR proof, 2018](https://arxiv.org/html/1809.09550v1) | Conflict-free construction for a particular SIM-commutative region; revised Coq proof | Does not establish one practical fast construction covering every region |
| [Laws of Order, 2011](https://perso.telecom-paristech.fr/kuznetso/pubs/fences.pdf) | RAW/AWAR necessity in some executions of specified strongly noncommutative operations | Not a requirement for every read or every execution |
| [DAP STM limitations](https://hagit.net.technion.ac.il/files/2015/09/AHM-DAP.pdf) | Incompatibilities involving DAP, invisible reads and successful read-only transactions | Must retain exact progress and DAP premises before applying the bound |
| [ERA theorem, 2023](https://csaws.cs.technion.ac.il/~erez/Papers/era-podc23.pdf) | Tradeoff between ease of integration, robustness and applicability of SMR | Structure-specific protocols are not universally excluded |
| [Linux RCU](https://docs.kernel.org/RCU/rcu.html) | Low-overhead readers and delayed reclamation are mature mechanisms | Invisible/read-mostly access is not itself novel |
| [Silo, 2013](https://people.csail.mit.edu/stephentu/papers/silo.pdf) | Read-set validation without writes to read-only records; distributed TIDs; epochs for commit/recovery | A shared epoch spanning subsystems is not a new model by itself |
| [The Inherent Cost of Remembering Consistently, 2018](https://infoscience.epfl.ch/record/232484/files/spaa-techrep.pdf) | Persistent-fence bound under a lock-free byte-addressable NVM model | Does not prove one fsync per disk transaction or forbid group commit |
| [Timing wheels, 1987](https://www.cs.columbia.edu/~nahum/w6998/papers/sosp87-timing-wheels.pdf) | Hashed/hierarchical timer management; cancellation costs and stale timer space | Time buckets and delayed cancellation are established |
| [Redis ebuckets, 2024](https://redis.io/blog/hash-field-expiration-architecture-and-benchmarks/) | Radix-indexed expiry groups and same-deadline segments | A binary heap alone is an insufficient state-of-the-art comparison |
| [FASTER, 2018](https://www.microsoft.com/en-us/research/wp-content/uploads/2018/03/faster-sigmod18.pdf) | Cache-line index, record allocator, mutable hot region and hybrid log | Combining lifetime/location/persistence in a log is already established |
| [Locality and Fast Paths in Buffer Pool Translation, 2026](https://link.springer.com/article/10.1007/s13222-026-00558-4) | Validated frame hints bypass a hash-table lookup; locality-dependent benefit | Self-validating cached locations do not establish novelty |

## Direct antecedents of deferred deadline maintenance

1. **HAProxy v1.8.0**, [task header](https://github.com/haproxy/haproxy/blob/v1.8.0/include/proto/task.h)
   and [task queue implementation](https://github.com/haproxy/haproxy/blob/v1.8.0/src/task.c):
   one embedded waiting node, stored queue key no later than actual expiry;
   extension can leave it in place, an earlier deadline causes requeue, and an
   apparently due task is revalidated/requeued. This is a direct timer precedent.
2. **Go runtime**, [time.go](https://go.dev/src/runtime/time.go): actual `t.when`
   and heap timestamp differ; modified timers and conservative minima support
   delayed adjustment. It can scan during adjustment, so its exact cost bounds
   should not be inferred from the idea alone.
3. **libev**, [official manual](https://pod.tst.eu/http://cvs.schmorp.de/libev/ev.pod),
   "Be smart about timeouts": activity can update a time field; the callback
   checks whether the timeout is still due and reschedules if necessary.
4. **D* Lite**, [Koenig/Likhachev 2002](https://www.cs.cmu.edu/~maxim/files/dlite_icra02.pdf):
   lower-bound priorities and recomputation at minimum extraction occur in a
   different application domain.
5. **LaB-PQ**, Dong et al., SPAA 2021,
   [Efficient Stepping Algorithms and Implementations for Parallel Shortest Paths](https://www.cs.ucr.edu/~ygu/papers/SPAA21/stepping.pdf),
   section 4.2/Algorithm 2: lazy batched tournament updates and threshold
   extraction share paths; the batch work bound O(b(1+log(n/b))) is published.
   Its dirty-path Sync differs from leaving irrelevant conservative minima
   unrefreshed, but neither tournament batching nor this path-counting argument
   can be claimed as original here.

## Strong timer controls not yet implemented in the lab

- [timeout.c](https://25thandclement.com/~william/projects/timeout.c.html):
  tickless hierarchical wheel with occupancy bitmaps; do not handicap a wheel
  by forcing it to traverse every empty tick.
- [Ratas](https://www.snellman.net/blog/archive/2016-07-27-ratas-hierarchical-timer-wheel/):
  maintenance-budget/continuation design and wheel tradeoffs.
- [Caffeine TimerWheel](https://github.com/ben-manes/caffeine/blob/master/caffeine/src/main/java/com/github/benmanes/caffeine/cache/TimerWheel.java):
  intrusive wheel with actual-deadline rechecking and rescheduling.
- Integer-key radix/vEB/y-fast approaches invalidate any unqualified assertion
  that exact deadlines necessarily require comparison-heap logarithmic updates.

## Current originality decisions

| Candidate claim | Decision |
|---|---|
| Reusable validated bucket/location hint | Rejected as an originality claim: direct precedents |
| One bounded timer certificate, defer extension repair | Rejected as an originality claim: HAProxy/Go/libev |
| Batch repair shared tournament paths | Rejected as an originality claim: LaB-PQ and standard ancestor counting |
| Conservative tournament specialized to monotone extensions | Experimental control only; combination/specialization is insufficient evidence of substantial originality |
| A stronger maintenance-debt bound with equal semantics and complete costs | Open; requires a genuinely distinguishing construction/proof and stronger controls |
