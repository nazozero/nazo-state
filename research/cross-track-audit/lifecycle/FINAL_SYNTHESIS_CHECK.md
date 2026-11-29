# Final synthesis quality gate

Reviewed checkpoint: `e4743a0748e783bebbd7746edddb78c878ee7ef4` (C9).
Reviewed files: `REPORT.zh_CN.md` and `NEXT_RESEARCH.md`, focused on #2/#4/#5/#17,
dependency frontiers, migration barriers and residual-publication tasks.
This is a source/evidence review. No new mathematical test, benchmark or search
was added or executed, and neither root document was edited by this reviewer.

## Substantive corrections or clarifications sent to root

### 1. Attribute measurement-source checks correctly

`REPORT.zh_CN.md` section 6 places "30 measurement-source hashes" in the #17
row. The retained `lifecycle/numerical-audit.json` has 30 source-check entries
across three tracks: **#2: 7; #4: 5; #17: 18**. The 663,564 raw samples belong
entirely to #17 and are correctly attributed. Move the total to the paragraph
after the table or put 18 in the #17 row and state the combined total separately.
This changes evidence attribution, not a scientific result.

### 2. Make the #4 confirmation domain and cost window explicit

The extra early 65,536-slot descriptive win is for **setup + active + drain**,
summed per run before taking the median. The values 836,773 ns and 1,024,796 ns
are correct for that window. The strengthened three-case matrix used
`n=1,048,576`; it did **not** recheck this newly noted 65,536-slot cell.

The report's sentence that all three strengthened comparisons remain negative
is correct, but should not be read as a failed replication of the new cell.
Suggested addition: "该视图为每轮 setup+active+drain 后取中位数；强化轮仅覆盖
1,048,576 槽，新增的 65,536 槽比较尚未复验。" This keeps the original negative
confirmation and the unconfirmed accounting observation separate.

### 3. Resolve the R1 overlap-stage ambiguity

R1 first defines one writer, then requires "重叠修复" in M/C, while multiple
writers are listed as a later gate. These can be consistent, but the intended
execution model must be stated. A reader spanning two successive repairs is
different from two simultaneously active repair descriptors, and both differ
from independently publishing writers.

For the smallest initial model, require a paused reader to span successive
single-writer repairs, and move true multiwriter overlapping repairs to the
stated later gate. Alternatively, explicitly allow one writer to interleave
several pending repairs and define their logical order/descriptor population.
Do not accidentally make a stronger multiwriter result a prerequisite for the
first correct single-writer construction. The existing requirement to charge
descriptor discovery, retries, retained descriptors and temporary paths is
appropriate.

### 4. Carry migration premises into its executable follow-up

The short migration bullet in `NEXT_RESEARCH.md` should link to
`lifecycle/MIGRATION_BARRIER.md` and retain the decisive conditions of that
positive control: one cleaner; fixed cutoff and physical scan domain; position
locks retained through the phase; source/destination protection and
revalidation; cursor advancement before releasing the scanned position lock;
and **direct current-state expiry removal** when a due record crosses outside
the remaining domain.

Its guarantee concerns phase-start incarnations that remain continuously due;
new arrivals or newly shortened records need not be covered by that phase. Its
bound is N completed slot inspections, including empty retained capacity, not
a bound on waiting, all migrator work, or retained historical memory.

Combining the barrier with installed/dirty/pending evidence is a valid next
question. If direct removal is replaced by transferring a notification, the
new task must prove notification coverage, bounded retained obligations and
finite progress; it cannot simply inherit the existing N-scan proof. This is
an explicit unresolved variant in the source proof, not an implementation
detail already settled by it.

## No other substantive issue found in the assigned scope

The summaries correctly retain the fixed scalar/SC/nonreused-generation scope
of #2, separate TTL from borrow reclamation, qualify coverage and count-only
horizon arguments, and require future-update compatibility for shared leases.
They distinguish #17's original `D+R<=N`, adaptive `N+T`, and conditional
`W+2N+1` own-step bounds from wall-clock or scheduler guarantees. Static
SSN/ESSN statements are not promoted into concurrent transaction protocols.

The frontier summary keeps all-ideals reachability and exact distinguishability,
counts bits rather than words, distinguishes fixed chain partitions from order
dimension, and does not treat offline chain cover as an online stream algorithm.
The residual summary correctly retains the original tight four-boundary result,
the separate ordered two-boundary construction, their different temporary-path
costs, and the still-unproved edge/certificate publication protocol. It does not
turn a limited counterexample into rejection of the entire direction.

The five scientific stages permit incomplete or initially slow mathematical
constructions while retaining final semantic/performance obligations. No
additional test expansion is needed to address the four documentation points.
