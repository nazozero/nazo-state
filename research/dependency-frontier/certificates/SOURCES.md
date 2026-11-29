# Primary-source scope for certificate controls

Retrieved 2026-11-29. These sources are controls for attribution and model
comparison, not evidence that the new construction has worldwide priority.

- Yu Xia, Xiangyao Yu, Andrew Pavlo, Srinivas Devadas, *Taurus: Lightweight
  Parallel Logging for In-Memory Database Management Systems*, PVLDB 14(2),
  pp. 189–201. [Original PDF](https://db.cs.cmu.edu/papers/2020/p189-xia.pdf).
  Read §§2.2, 3.1, 3.2 and 4.1. Dependency vectors and dependency-aware commit
  conditions are existing techniques. Section 4.1's anchor compression can
  increase reconstructed dependency entries; its recovery obligation therefore
  differs from exact historical ideal membership. It explicitly discusses a
  compression/recovery-parallelism tradeoff. The C1–C8 exact-query model must
  not claim Taurus's vector or anchoring mechanism as new.

- Derek Murray et al., *Naiad: A Timely Dataflow System*, SOSP 2013.
  [Author-hosted original PDF](https://www.microsoft.com/en-us/research/wp-content/uploads/2013/11/naiad_sosp2013.pdf).
  Publication metadata and PDF retrieval checked here; detailed progress-frontier
  interpretation is independently covered by this branch's `sources/` review.
  Do not describe a frontier antichain or dependency-oriented coordination in
  general as a new invention.

- R. P. Dilworth, *A Decomposition Theorem for Partially Ordered Sets* (1950).
  [Original paper](https://mathweb.ucsd.edu/~asuk/dilworth.pdf).
  Inherited reading from the fixed parent `lifecycle/FRONTIER_DERIVATION.md`;
  not independently reread in this subtask. The chain partition theorem is prior
  work. C3's monotone signature runs are an elementary consequence, not a claimed
  new chain-decomposition theorem.

No Lean development was invoked. The parameterized arguments are in THEORY.md;
`check_certificates.py` is independent executable finite evidence.
