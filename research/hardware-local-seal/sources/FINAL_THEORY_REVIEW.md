# Final independent review of theory and safety claims

Reviewed the final working versions of `REPORT.zh_CN.md` and `README.md`,
cross-checking `INDEPENDENT_REVIEW.md`, `LINE_GROUP.md`, `NATIVE_LIFETIME.md`,
`DURABILITY.md`, the relevant group/native code, and the existing verification
receipt. No tests were rerun and no measured source was changed in this review.

**Disposition:** the report accurately states the currently established
theoretical and safety boundaries. No unresolved blocking overclaim was found.
This is a scoped independent review, not authorization to merge main.

1. **Release/Acquire.** The report preserves serial-writer order, fixed
   footprints, packed-word uniqueness and the happens-before history contract.
   It does not call the small reads-from control a complete Rust memory-model
   checker. One ambiguous sentence was corrected: the invalid weakening is
   *Relaxed non-seal stores with only the final seal Release*. Keeping other
   stores SC would still satisfy the required release capability and is not
   the rejected protocol. The correction was checked in the final report.
2. **Physical support.** The weighted parameter optimum is exact only for the
   declared frozen cost function. The same-layout 15-store/3-line versus
   11-store/4-line experiment records address support, not coherence messages.
   The report charges selection/preparation and preserves both favorable and
   unfavorable timing observations; it does not claim a global performance
   win or identify cache-coherence traffic without counters.
3. **Finite generation.** `Arc::get_mut` supplies actual exclusive ownership
   after consuming matching capabilities. The code rejects extra readers,
   wrong allocations and pending repair. Rebase is O(K) quiescent normalization
   in the same allocation, not concurrent wrap under arbitrary paused readers.
4. **Native ownership.** Registry locking protects the handle-to-Arc acquisition
   gap, while returned Arcs protect subsequent use and slot reuse. The report
   explicitly states that the registry lock already supplies atomicity and
   that adding Local Seal is redundant in this compatibility witness. It
   preserves lock/Arc/allocation/destruction costs and paused-guard limits.
5. **Durability and panic.** The report puts successful sync before Repair
   creation, names finish-on-drop publication, and retains the concrete
   failed-sync/Drop negative control. I/O error means uncertain durable outcome
   and fail-stop, not guaranteed rollback. It does not claim that parsing a
   valid prefix alone authorizes appending beyond a damaged tail.
6. **Actual file evidence.** The report and README explicitly disclose that
   the file smoke ran on `/tmp` tmpfs. It establishes syscall/record/reopen
   plumbing, not physical-media, power-loss, namespace or VM-crash durability.
   CRC controls are not presented as collision-free corruption detection.

The separate restrictions on dynamic layouts, conflicting writers, arbitrary
native payload recovery, online reclamation and full-engine semantics remain
visible. Maintaining those boundaries is essential when citing the new
results in subsequent rounds.
