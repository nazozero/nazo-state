# Dynamic directories, migration and finite lifetime phases: prior-art audit

Date: 2026-11-29. Review type: original-paper and pinned-source inspection; no performance run, implementation change, fresh build, or machine-checked proof in this audit.

## Finding

**The proposed ingredients currently constitute an adaptation of known methods. This search establishes no affirmative originality gap.** Stable logical identities, forwarding, mutation barriers, generation separation, finite collection worklists, and delayed reclamation all have close prior art. A new implementation or a small counterexample can be useful research evidence without making these mechanisms new.

The most relevant distinction is between four separate promises:

1. An item remains reachable while storage changes.
2. A phase has a complete, finite set of logical obligations.
3. A handle still names the same incarnation when a slot is reused.
4. Old storage becomes reclaimable within a stated resource or time bound.

None of these promises implies the other three. In particular, segmented growth and stable keys alone provide neither a bounded exact scan nor bounded physical reclamation.

This review uses five closely related problem families below. It does not inspect other contemporaneous Nazo-State round-two results. The project model reviewed here was supplied as a short interface description by the internal baseline auditor: a phase is **given** a complete starting list of incarnation tokens; relocation changes an ideal atomic mapping; token consumption atomically resolves, checks the current record, and conditionally deletes. The list-construction protocol, actual concurrent resolver, generation exhaustion, outstanding borrows, and directory reclamation are explicitly outside that model. No conclusion below treats those missing operations as implemented or free.

## 1. Split-ordered lists: growth without moving existing elements

**Original result.** Shalev and Shavit's JACM 2006 paper [P1] keeps elements in one ordered list and adds bucket headers as the directory grows. Section 2.4 already proposes a main array of lazily allocated segments. Extra directory levels are an asymptotic cost, even when a small fixed number covers a practical address space. Theorem 3.6 gives set linearizability. Theorem 3.7's wait-freedom is relative to the underlying list and counter primitives; it is not a bound on machine steps for a lock-free list implementation. Theorem 3.15's constant-average analysis assumes a uniform global hash distribution; the stronger per-operation expectation also needs bounded extendibility rate. The paper studies extension, not arbitrary shrinking, and delegates node reclamation to another protocol.

**Implementation check.** In libcds 2.3.3 [C1, C2], `expandable_bucket_table` fixes `nSegmentCount`, `nSegmentSize`, and `nCapacity` at construction. The default is 1,024 segments of 512 buckets. Segments are allocated lazily; the top pointer array is already sized. `inc_item_count` only doubles the logical bucket count while it is below `m_Buckets.capacity()` and stops raising bucket count at that limit. The reviewed implementation destroys allocated segments in its destructor. Its use of the word “expandable” does not establish unlimited growth, concurrent shrink, or prompt return of empty directory storage.

**Transfer boundary.** This is a direct control for avoiding relocation by keeping records in stable allocations. It does not supply a phase-start incarnation snapshot. Avoiding movement reduces one proof obligation but leaves insertion/deletion visibility, stale handles, and reclamation. Nor does a constant number of pointer levels on a particular machine prove a capacity-independent theoretical constant when the address-space parameter is allowed to grow.

## 2. Enumeration during change: forwarding versus a structural snapshot

### 2.1 OpenJDK ConcurrentHashMap

The pinned JDK 21 implementation [C3] is a concrete forwarding protocol. Resizers claim ranges through `transferIndex`; `sizeCtl` distinguishes resize generations. A nonempty old bin is locked and revalidated. The corresponding new bins are published before the old bin becomes a `ForwardingNode`. Readers follow forwarding; writers coordinate with the bin protocol. `Traverser` saves old table/index information in `TableStack` while following a resize, then restores the traversal state. These mechanisms are more substantial than “scan the new length.”

The public iterators remain weakly consistent. They are not a supplied exact set of all phase-start incarnations. Bin locking also permits an arbitrarily delayed owner to stall operations requiring that bin. Old nodes and tables rely on Java object lifetime management. Some transfer paths allocate new nodes that share key/value references; this is not a proof that an owned arbitrary Rust value can be duplicated or moved while a borrow remains outstanding.

### 2.2 Ctries are a stronger inventory-construction control

Prokopec, Bronson, Bagwell and Odersky's PPoPP 2012 paper [P2] provides linearizable snapshots and consistent iteration through generations, path copying and GCAS/RDCSS. Merely reading the old generation before a later update is insufficient: the update must validate the root generation at commitment. Section 4.2 uses separately allocated generation objects to avoid integer overflow, and avoids using historical roots as generation objects because that would retain old versions. GCAS also requires a newly proposed node to be private before publication and prevents recycled-object confusion.

The paper's constant-size snapshot operation defers rebuilding to later accesses and updates. It is not constant total lifecycle cost, constant full enumeration cost, or wait-free latency under arbitrary interference. The Scala 2.13.12 source [C4] makes this explicit operationally: `readOnlySnapshot()` reads the root/main node, tries `RDCSS_ROOT`, and retries on failure; subsequent writes renew generations. A read-only snapshot retains the old structure.

**Transfer boundary.** A structural snapshot can provide a known route to a finite inventory; therefore “a finite inventory during dynamic growth is possible” is not a new capability. If values are references to independently mutable records, the structural snapshot does not freeze their TTL fields. Checking each token against the current incarnation/deadline still needs its own atomicity protocol. Held snapshots can retain historical storage. A comparison that only uses a weak iterator and excludes a snapshot-capable control would leave an important alternative unexamined.

## 3. Moving and incremental garbage collection: barriers plus finite phases

### 3.1 Cheney and Baker

Cheney's 1970 original algorithm [P3] copies reachable cells to a new area, leaves forwarding information in old cells, and advances a scan pointer until it catches the allocation pointer. Forwarding prevents repeated copying through cycles. The presentation is a serial collection algorithm; it does not establish correctness against a concurrent mutator.

Baker's 1978 paper [P4] adds incremental copying on a **serial real-memory machine**. Access primitives ensure observed cells are in to-space; allocations perform a bounded amount of old-object scanning. With maximum accessible old population `N`, semispace size `M > N`, and work parameter `k`, the derivation requires `k > N/(M-N)` and obtains the corresponding space/work tradeoff. Pointer forwarding makes each old cell a once-only copying obligation. Bounds assume bounded primitive costs and additional conditions on the stack. They do not include virtual-memory faults, arbitrary callbacks, or concurrent lock waits. If cleanup progress is charged only to allocation, a client that stops allocating does not thereby schedule further collection work.

### 3.2 Dijkstra et al.: a particularly close counterexample and termination proof

The original 1978 manuscript [P5], Section 4, makes a reachable target alternate between references from two nodes so a collector observing them separately can keep missing it. This is a reference-reachability example, **not literally physical relocation of the target**, but it directly precedes the need for mutator cooperation.

The model has a fixed universe of `M` nodes, including free-list nodes, and restricted pointer updates. The coarse-grained barrier shades the new target; the finer protocol uses stronger propagation invariants. Colors do not become lighter during marking. The integer rank

`k + M * (number of nonblack nodes)`

decreases on each marking-loop iteration and is preserved by mutator steps. Starting with `k = M`, it yields at most `M(M+1)` such iterations. This is a logical-work bound under the stated fixed-universe and mutation rules, not a bound on elapsed time or arbitrary heap growth. The paper also gives an explicit failure of a tempting split of the barrier.

### 3.3 Brooks-style forwarding in an actual concurrent collector

Brooks's 1984 bibliographic record [P6] was verified, but its publisher PDF returned HTTP 403. **The original Brooks proof was not read in this audit.** Mechanism claims here instead rely on the original Shenandoah 2016 paper [P7] and pinned OpenJDK source.

The 2016 paper uses an extra forwarding word, a fixed collection set, snapshot-at-the-beginning marking, and mutator barriers. A write cannot silently update an obsolete from-space copy; evacuation establishes the current copy first. Copy publication uses a winner-selecting CAS. Reference updating and root handling are additional collection work; the design includes stop-the-world root phases. These conditions explain why an indirection pointer alone is not the algorithm.

The JDK 21 implementation [C5–C7] is not identical to the 2016 object layout: it encodes forwarding in the mark word. `try_update_forwardee` selects a copy; load barriers can resolve or help evacuate. Evacuation allocates and copies the object's size, handles allocation failure, and disposes of losing speculative allocations according to allocation origin. The reference-healing code explicitly preserves ordering across references to the same logical object. This is runtime-managed Java memory, with barriers over the relevant accesses, not a Rust ownership or `unsafe` soundness proof.

**Transfer boundary.** Finite initial obligations, forwarding, and cooperating mutations are direct prior art. Their useful contribution here is a list of conditions to prove, not permission to rename a collector as a new state-store algorithm. Moving a value's physical bytes also conflicts with the requested zero-copy objective unless the relevant cost is stated explicitly. Moving only an owning pointer is a different cost/ownership model.

## 4. Retired storage: address protection is distinct from logical identity

### 4.1 Hazard pointers

Michael's TPDS 2004 paper [P8] requires continuous hazard protection from a time when a record is known safe through the last hazardous reference. The standard acquisition pattern is source load, hazard publication, source revalidation, then dereference. With `P` participants, `K` hazards each and `H = PK`, the scan threshold is `R = H + Omega(H)`. A scan batches `R` retired records; hash-based membership gives expected linear scan work, and the bounded-participant model bounds unreclaimed retired records by a quantity proportional to `PR`. A permanently stalled participant can keep protected records alive, but does not force every subsequently retired record to remain alive.

The wait-free reclamation component does not make a retrying protect operation wait-free or give a finite lifetime to each protected object. The WG21 authors' proposal [P9] separately exposes the retry in `protect` and revalidation in `try_protect`; this audit makes no claim about its later standardization status.

### 4.2 Epoch and grace-period schemes

Brown's PODC 2015 paper [P10] explains why ordinary EBR can retain unbounded memory when a participant remains active indefinitely. Its assumptions include no retained raw record references between quiescent operations. DEBRA distributes announcement checking, reducing amortized bookkeeping. DEBRA+ adds operating-system signal-based neutralization and recovery constraints to obtain a stronger bound (`O(mP^2)` retired records for maximum `m` retirements per operation). Those assumptions do not follow for arbitrary lock holders, callbacks or nonrestartable operations, and are not a portable standard-library-only Rust primitive.

The versioned Linux RCU specification [D1] guarantees that a completed grace period covers the required preexisting readers. Asynchronous retirement permits the updater to return before the callback actually reclaims memory. It does not by itself bound how long a delayed reader may keep an old directory alive, nor does it turn a collection of separate record updates into one atomic snapshot.

**Transfer boundary.** A resolver must protect any old directory or handle cell **before accessing it**, not just protect the eventual value. A lock inside an already freed cell cannot protect that access. Conversely, protecting a cell from deallocation does not make its mapping current: logical generation/location validation remains necessary. Reclaimable object count, retained bytes, scan work, and per-object reclamation latency require different bounds.

## 5. Generational handles: stable identity has finite representation and retention costs

The slotmap 1.1.1 documentation [D2] and source [C8] provide a direct identity control. A key contains an index and version; lookup checks the version. In `basic.rs`, records reside in a `Vec`, insertion reuses a free slot or pushes a new slot, and removal increments the version with wrapping arithmetic. Keys therefore survive growth even when a vector allocation moves; they do not promise a stable value address. Mutation uses exclusive `&mut self`, so this is not a concurrent resolver.

The crate documents possible stale-key aliasing after approximately `2^31` reuse cycles of one slot. It also retains per-slot history and cannot simply shrink away that metadata. The `Vec` growth path does not make every insertion worst-case constant work. Slotmap-careful 0.9.1 [D3] prevents key reuse by permanently disabling exhausted slots, and explicitly documents historical memory growth even with little live data. Only its published documentation was reviewed here; slotmap's underlying implementation was inspected directly.

**Transfer boundary.** A wider integer postpones wrap; it does not prove permanent nonaliasing. Discarding generation metadata and later recreating a segment with initial versions can revive an old token. Suitable choices include bounded token lifetimes, nonreusing identities with admission/exhaustion handling, or a proved reclamation rule that excludes all old token holders. These choices have different guarantees and costs. They cannot be erased from a model by naming an identifier “stable.”

## Discrete consequences for the proposed model

The following are audit deductions and proof obligations, not claims of a new algorithm or general impossibility theorem.

### What the supplied-token abstraction proves

Let `I0` be a complete finite list of distinct phase-start incarnation tokens. Let consuming a token be one atomic operation that either finds that incarnation absent or resolves its current record and conditionally deletes it using the current deadline. Assume relocation preserves incarnation identity, introduces no missing mapping interval, and cannot cause consumption to target a different incarnation.

If each token is consumed once, at most `|I0|` token consumptions occur. Any member of `I0` that stays present and due until its own consumption is deleted at that consumption. A renewal before the atomic check is respected. New incarnations created after the boundary are outside this phase's coverage. This elementary finite-worklist argument is compatible with established collector and snapshot methods; it is not their concurrent implementation.

The useful falsification tests are correspondingly exact: allow the logical object to cross the cursor into an already inspected physical slot; let a scan chase a length that keeps increasing; reuse a slot without checking the intended incarnation; or split resolve/check/delete so the mapping changes between them. A failed unrestricted variant does not refute an implementation whose barrier or generation protocol forbids that transition.

### What a concrete implementation must add

| Obligation | Evidence required before claiming it | Costs that must remain visible |
| --- | --- | --- |
| Complete phase inventory | A linearization point or stated weaker admission rule; proof every relevant incarnation enters some finite phase | Snapshot or registry construction, structural copying, frozen-root retention |
| Valid current mapping | Publication order and a load/protect/lock/revalidate or equivalent protocol | Retries, indirections, lock waits, migration assistance |
| Once-only logical processing | Token identity separate from physical slot; explicit behavior on removal/reinsertion | Generation storage and exhaustion handling |
| Current TTL deletion | Recheck current incarnation and deadline atomically with removal | Contention and validation work; this is not a multi-record snapshot |
| Eventual cleanup across phases | Fair service plus admission of births/updates missed by the previous cutoff | Recurring phase overhead and any mutator-paid work |
| Safe outstanding borrows | A lifetime rule that excludes movement/free during each borrow, or keeps referenced storage stable | Guards, stable allocations, pinning or locks |
| Directory retirement | Reachability and lifetime proof for old roots, segments and forwarding chains | Retained versions, participant stalls, all eventual deallocation |

“One token once” gives a bound on logical processing count. To turn it into a bound on primitive work, let `c(t)` include resolution, validation, retries, waiting/assistance as appropriate, and deallocation work charged to token `t`. Then total work is

`inventory_cost + sum(t in I0) c(t) + directory_retirement_cost`.

There is no constant bound on `c(t)` merely because a handle is stable. For example, repeated permitted migration can extend forwarding chains, concurrent changes can repeatedly invalidate a speculative resolver, and an arbitrary Rust `Drop` can do unbounded application work. A proof may constrain these effects, but must state that constraint. An elapsed-time bound additionally needs scheduling, allocator and blocking assumptions.

### Dynamic growth does not imply bounded scan or bounded memory

For a segmented-directory claim, identify at least: live record count `N`, captured token count `n_phase`, allocated directory capacity `C`, retained directory generations `V`, participating threads `P`, per-thread protections `K`, and retained payload bytes `B`. They are not interchangeable.

For example, freezing a physical capacity `C` bounds the number of indices but does not cover arbitrary motion behind the cursor. Retaining stable segments prevents those addresses from moving but can retain capacity from a historical peak. Snapshotting a root bounds the phase's logical population while keeping historical paths live. Reclaiming a root after readers finish requires a reader-lifetime premise; allowing an arbitrarily stalled reader defeats a uniform grace-period latency bound. None of these examples proves an impossibility for all designs. They disprove the corresponding unqualified implication.

Likewise, a Rust `&V` is an address-bearing borrow, not a logical token that follows forwarding. A generational key can be resolved anew after migration; an already returned reference needs storage lifetime and aliasing guarantees for its full lifetime. Java collector source cannot supply that argument for a generic Rust implementation.

## Research disposition

The immediate defensible result is a **known-method adaptation with explicit model boundaries**. The two-location failure is a project-specific counterexample to an overly weak scan contract; its general interference pattern is old. Finite inventories, generation validation, forwarding, deferred copying and retirement are also old. Not finding one paper with the project's exact combination is not evidence that the combination is original.

A further implementation can still be useful if it supplies the missing concrete protocol and measures its complete cost. Any later originality claim needs a specific new guarantee or result against these stronger controls, under equal lifetime and visibility semantics. This review neither proves such a result impossible nor identifies an established open problem solved by the proposed abstraction.

## Source ledger and exact inspection scope

### Original papers and author specifications

- **[P1]** Ori Shalev and Nir Shavit, *Split-Ordered Lists: Lock-Free Extensible Hash Tables*, JACM 53(3), May 2006, 379–405. [Author-hosted original PDF](https://people.csail.mit.edu/shanir/publications/Split-Ordered_Lists.pdf). Read growth/memory discussion, segmented directory Section 2.4, and Theorems 3.6, 3.7 and 3.15 with assumptions.
- **[P2]** Aleksandar Prokopec, Nathan G. Bronson, Phil Bagwell and Martin Odersky, *Concurrent Tries with Efficient Non-Blocking Snapshots*, PPoPP 2012, 151–160, DOI [10.1145/2145816.2145836](https://doi.org/10.1145/2145816.2145836). [EPFL original PDF](https://chara.epfl.ch/~prokopec/ctries-snapshot.pdf); [author mirror](https://aleksandar-prokopec.com/resources/docs/ctries-snapshot.pdf). Read Sections 4, 4.1 and 4.2, especially GCAS commitment, its private-node precondition and generation representation. The author mirror timed out; the EPFL indexed original was available.
- **[P3]** C. J. Cheney, *A Nonrecursive List Compacting Algorithm*, CACM 13(11), November 1970, 677–678. [Original two-page scan](https://bernsteinbear.com/assets/img/cheney.pdf). Read copying, forwarding and scan termination; the host is a mirror, not a secondary exposition.
- **[P4]** Henry G. Baker Jr., *List Processing in Real Time on a Serial Computer*, CACM 21(4), April 1978, 280–294. [Author archive](https://www.plover.com/misc/hbaker-archive/RealTimeGC.html). Read serial algorithm, space/work derivation and stack limitations.
- **[P5]** Edsger W. Dijkstra, Leslie Lamport, A. J. Martin, C. S. Scholten and E. F. M. Steffens, *On-the-Fly Garbage Collection: An Exercise in Cooperation*, CACM 21(11), November 1978, 966–975. [Original manuscript transcription, EWD630](https://www.cs.utexas.edu/~EWD/transcriptions/EWD06xx/EWD630.html). Read Sections 3–6, including the failed barrier split and fine-grained invariants. The rank's iteration bound above is the direct arithmetic consequence of the displayed rank and initialization, not an experimentally measured result.
- **[P6]** Rodney A. Brooks, *Trading Data Space for Reduced Time and Code Space in Real-Time Garbage Collection on Stock Hardware*, LFP 1984, 256–262. [Author bibliography](https://people.csail.mit.edu/brooks/publications.html); DOI [10.1145/800055.802042](https://doi.org/10.1145/800055.802042). Bibliography verified; original PDF blocked with HTTP 403. No full-text proof review claimed.
- **[P7]** Christine H. Flood, Roman Kennke, Andrew Dinn, Andrew Haley and Roland Westrelin, *Shenandoah: An Open-Source Concurrent Compacting Garbage Collector for OpenJDK*, PPPJ 2016, DOI [10.1145/2972206.2972210](https://doi.org/10.1145/2972206.2972210). [Original paper copy](https://tech-notes.accel.dk/programming/java/java12/docs/PPPJ2016.pdf). Read collector phases, forwarding and barriers. This copy contains an author-upload cover sheet; it is the paper, not a blog summary.
- **[P8]** Maged M. Michael, *Hazard Pointers: Safe Memory Reclamation for Lock-Free Objects*, IEEE TPDS 15(6), June 2004, 491–504, DOI [10.1109/TPDS.2004.8](https://doi.org/10.1109/TPDS.2004.8). [Original paper mirror](https://www.cs.otago.ac.nz/cosc440/readings/hazard-pointers.pdf); [second original-paper mirror](https://www.eecg.utoronto.ca/~amza/ece1747h/papers/hazard_pointers.pdf). Read Sections 3.3–3.4, Theorem 1 conditions, `H`/`R` threshold and batch analysis through the indexed full text after direct opens failed.
- **[P9]** Maged M. Michael et al., *Hazard Pointers: Proposed Interface and Wording for Concurrency TS 2*, WG21 P1121R3, 2021-04-09. [Authors' proposal](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2021/p1121r3.pdf). Read `protect`/`try_protect` semantics and reclamation preconditions; historical proposal only.
- **[P10]** Trevor Brown, *Reclaiming Memory for Lock-Free Data Structures: There Has to Be a Better Way*, PODC 2015, DOI [10.1145/2767386.2767436](https://doi.org/10.1145/2767386.2767436). [Author-hosted original PDF](https://mc.uwaterloo.ca/pubs/debra/paper.podc15.pdf). Read EBR premise, DEBRA announcement checking, and DEBRA+ fault-tolerance assumptions. Do not conflate this 2015 paper with later expanded versions.
- **[D1]** Paul E. McKenney et al., Linux RCU design requirements, [version 6.13 documentation](https://www.kernel.org/doc/html/v6.13/RCU/Design/Requirements/Requirements.html). Read fundamental grace-period guarantee and synchronous/asynchronous retirement distinction.
- **[D2]** slotmap 1.1.1, [crate-author documentation](https://docs.rs/slotmap/1.1.1/slotmap/). Read generation wrap, storage retention and container variants; source checked separately below.
- **[D3]** slotmap-careful 0.9.1, [crate-author API limitations](https://docs.rs/slotmap-careful/0.9.1/slotmap_careful/struct.SlotMap.html). Read exhausted-slot and historical-memory limitation. This wrapper was not built or audited in full.

### Pinned implementation sources

The SHA values below are **Git blob IDs returned by the repository connector**, not release commit hashes. They identify the source contents reviewed. Tags are recorded for human reproducibility. Code inspection establishes what these revisions implement; it is not a full independent correctness proof of each upstream project.

| ID | Repository version and source | Blob ID | Inspected protocol |
| --- | --- | --- | --- |
| C1 | libcds `v2.3.3`, [split_list_base.h](https://github.com/khizmax/libcds/blob/v2.3.3/cds/intrusive/details/split_list_base.h) | `1356d63a33baa6413dbf7c2647c1387a6b2625d6` | `expandable_bucket_table`, fixed metrics, lazy segment allocation and destructor |
| C2 | libcds `v2.3.3`, [split_list.h](https://github.com/khizmax/libcds/blob/v2.3.3/cds/intrusive/split_list.h) | `567177fcbf6a97d6868dfd569904a762a3c8b789` | `inc_item_count`, maximum bucket capacity; iterator qualifications |
| C3 | OpenJDK `jdk-21+35`, [ConcurrentHashMap.java](https://github.com/openjdk/jdk/blob/jdk-21%2B35/src/java.base/share/classes/java/util/concurrent/ConcurrentHashMap.java) | `024390f26d9069f67b4eb0e7297e9264ddec19e7` | Transfer publication, bin revalidation, forwarding find, `Traverser`/`TableStack`, iterator contract |
| C4 | Scala `v2.13.12`, [TrieMap.scala](https://github.com/scala/scala/blob/v2.13.12/src/library/scala/collection/concurrent/TrieMap.scala) | `7474d56cf3115b44b9c15eebc535f26d9070ff79` | `snapshot`, `readOnlySnapshot`, generation renewal and retry |
| C5 | OpenJDK `jdk-21+35`, [shenandoahForwarding.inline.hpp](https://github.com/openjdk/jdk/blob/jdk-21%2B35/src/hotspot/share/gc/shenandoah/shenandoahForwarding.inline.hpp) | `cf69eb67e4754adf21e103931500c792a2759cb5` | Mark-word forwarding and copy-publication CAS |
| C6 | OpenJDK `jdk-21+35`, [shenandoahBarrierSet.inline.hpp](https://github.com/openjdk/jdk/blob/jdk-21%2B35/src/hotspot/share/gc/shenandoah/shenandoahBarrierSet.inline.hpp) | `413dfe10faad90ec48c7e5bef525d7d24b91a7b2` | Load barrier, forward resolution and evacuation assistance |
| C7 | OpenJDK `jdk-21+35`, [shenandoahHeap.inline.hpp](https://github.com/openjdk/jdk/blob/jdk-21%2B35/src/hotspot/share/gc/shenandoah/shenandoahHeap.inline.hpp) | `4158f4bee22937da7fa30fa9e70292017a645457` | Reference healing order, allocation/copy, winner/loser handling and allocation failure |
| C8 | slotmap `v1.1.1`, [basic.rs](https://github.com/orlp/slotmap/blob/v1.1.1/src/basic.rs) | `641ae3ede9fc8c826cd08dbc267ea1212406f4d8` | Vector storage, free-list reuse, version-checked access and wrapping removal increment |

## Limit of the search

This is a focused audit of direct precedents, not an exhaustive novelty clearance. No new mathematical breakthrough is needed to explain the mechanisms reviewed. No Lean build or machine verification of these concrete implementations was performed or claimed in this task. The inaccessible Brooks original is an explicit source gap; the verified Baker, Dijkstra, Shenandoah, Ctrie, hazard-pointer papers and pinned implementation sources are sufficient to reject an unsupported claim that the listed ingredients are themselves new.
