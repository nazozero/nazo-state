# Transaction certificates: a separate local-to-global question

Research cutoff: 2026-11-29 (Asia/Shanghai). This is an extension of the same
independent research branch, not an input from another concurrent Nazo-State
researcher. It introduces no Rust implementation or performance claim.

## Primary sources read and their actual scope

1. **Wang, Johnson, Fekete, Pandis, DaMoN 2015, The Serial Safety Net**,
   [original proceedings PDF](https://event.cwi.nl/damon2015/papers/damon15-wang.pdf),
   DOI `10.1145/2771937.2771949`, especially sections 2–4 and appendix A.
   The underlying CC must exclude dirty reads and lost writes. SSN summarizes
   transitive back-edge reachability, then rejects a conservative exclusion
   window. It can reject acyclic histories. The paper distinguishes graph
   correctness from read/write/commit protocols and per-version bookkeeping.
   Its MVCC prototype is not a native non-Clone ownership protocol. The 2017
   journal expansion was located, but the attempted arXiv v2/v5 full-PDF fetches
   failed; this note does not pretend those full versions were read.
2. **Kitazawa, Ito, Yoshida, Shioi, ESSN**, arXiv
   [2511.22956v1](https://arxiv.org/html/2511.22956v1), submitted 2025-11-28;
   the [abstract/version page](https://arxiv.org/abs/2511.22956) was checked
   during this research. Sections 2–5 define the known total order, aligned
   version/read rules, backward minimum pi and forward maximum xi. Section 6.3
   describes a single-threaded Python history generator/checker with deferred
   decisions and a per-key high-water representation; it is not multicore Rust
   throughput evidence. The static criterion is a useful known control. This
   audit does not certify the concurrent pseudocode, imply a Lean rebuild, or
   treat the preprint as an independently validated storage implementation.
3. **Attiya, Hillel, Milani, Inherent Limitations on Disjoint-Access Parallel
   Implementations of Transactional Memory**, journal publication 2011,
   [author-hosted manuscript](https://hagit.net.technion.ac.il/files/2015/09/AHM-DAP.pdf),
   DOI `10.1007/s00224-010-9304-5`, sections 2, 3.1 and 3.2.
   Theorem 1 combines strict serializability, weak disjoint-access parallelism
   and invisible reads, with successful solo completion from quiescence in the
   model, to exclude guaranteed successful completion of all read-only
   transactions. Theorem 2 uses the paper's stronger DAP definition and t+1
   processes to require non-trivial access to at least t−1 base objects for
   some successful t-item reader (t>2). Do not erase these progress/DAP
   qualifications or infer a universal lock, global-counter or Rust cost bound.

These are prior art, not original mathematical discoveries of this project.
No performance number from these papers is used as a comparison to our code.

## A frozen, deliberately limited discrete question

Let G=(V,E) be a finite directed simple graph with V={0,...,n−1}, no self
edges, and the vertex number as a distinct total rank. An edge u→v requires u
to precede v. An edge is forward if u<v and backward if u>v. This is a graph
certificate problem: the model has no runtime transaction operations, memory
reclamation, crash recovery, wall-clock linearization or weak-memory steps.

Define the exact backward summary by increasing vertex number:

    pi(v) = min({v} union {pi(w) : (v,w) in E and w<v}).

All recursive dependencies have smaller rank, so one finite pass computes it.
For each vertex v, define

    eta(v) = max({-1} union {u     : (u,v) in E and u<v}),
    xi(v)  = max({-1} union {pi(u) : (u,v) in E and u<v}).

The static SSN control accepts iff eta(v)<pi(v) for every v. The static ESSN
control accepts iff xi(v)<pi(v) for every v. These expressions use the ordinary
u→v direction consistently; the 2015 SSN paper draws its dependency arrow in
the reverse visual direction. This note must not silently mix those conventions.

The proposed negative control replaces pi(v) by only the minimum rank of v
and its immediate backward neighbors, then applies the ESSN test. The concrete
question is whether this cheaper, non-transitive summary still certifies all
accepted graphs. It is not the actual SSN/ESSN recurrence or a reported defect
in either published protocol.

## Parameterized reasoning before enumeration

Exact recurrence gives pi(u)<=pi(v) on every backward edge u→v. Passing the
ESSN test gives pi(u)<pi(v) on every forward edge u→v. Every directed cycle
contains a forward edge, because a finite sequence of strictly decreasing
vertex numbers cannot return to its start. Composing the non-strict and at
least one strict inequalities around a supposed cycle contradicts pi(u)<pi(u).
Thus the exact ESSN static criterion is sufficient for acyclicity. Since
pi(u)<=u, xi(v)<=eta(v), so SSN acceptance implies ESSN acceptance.

This argument also clarifies why a potential is not a free algorithm: all
edges must obey their appropriate inequality in the same published graph.
Computing the exact summaries from an existing graph is O(n+|E|) with outgoing
and incoming adjacency. That is a full-graph calculation, not a claim of O(1)
concurrent commit, a reclamation protocol, or an incremental bound.

For the negative control, consider edges 0→2, 2→1, 1→0. One-hop minima are
(0,0,1), and its only forward check is 0<1, so it accepts a cycle. Exact
backward minima are (0,0,0), and the check at vertex 2 rejects. The missing
transitive dependency, rather than a numerical roundoff error, is decisive.

## Executed bounded check and novelty disposition

`../models/transaction_certificates.py` enumerated every directed simple graph
for n=1,2,3,4 at this fixed rank order; relabeling already covers all distinct
total rank choices. A separate Kahn topological-deletion algorithm computes
acyclicity. Complete verdict bitsets, edge numbering and minimal separating
examples are saved in `../results/transaction-certificates.json` together with
the script SHA-256. The script accepts `--output` for a non-destructive rerun.

| n | All graphs | Acyclic | SSN accepted | ESSN accepted | One-hop accepted cycles |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 1 | 1 | 1 | 1 | 0 |
| 2 | 4 | 3 | 3 | 3 | 0 |
| 3 | 64 | 25 | 23 | 23 | 3 |
| 4 | 4,096 | 543 | 413 | 421 | 223 |

Total: 4,165 graphs. Neither exact certificate accepted any cyclic graph;
SSN acceptance always implied ESSN acceptance. The four-vertex domain contains
eight graphs accepted by ESSN but not SSN, and 122 acyclic graphs rejected by
ESSN. These counts describe all abstract graphs in this finite domain, not
transaction abort rates or the distribution of realizable MVCC workloads.
They illustrate that a sufficient certificate may trade false rejection for
compact summaries; the cheap one-hop substitute instead loses soundness.

The frozen three-cycle was also checked explicitly. Do not equate this bounded
enumeration with the parameterized proof above, or with a machine-checked
concurrent protocol. A separate reviewer is checking the proof and recomputing
the verdict bitsets independently; this paragraph does not pre-announce that
review as passed.

This direction has a direct, established local-to-global certificate prior
art. Calling the same recurrence a physical potential or gauge constraint
would not make it original. Any continuation must identify a new, achievable
coordination/work advantage under the baseline's once-only callback, native
ownership, transaction and durable visibility contracts before adding code.
