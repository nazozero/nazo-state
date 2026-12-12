# Lua resource Arcs R1: original full normal recipe, two frozen arms

Parent/common: `e27c12ea46c95430ceeb7685865c12c0f16ba992`, tree
`fc2ce6a8267baf26254374427f5e34022ed97068`.
Candidate (inherited recipe role `native`):
`154d13ce16269b2eff8ff700f1c0b22e87032db3`, tree
`1cff755b29f21270ad0fe8b738032964ea290fe3`.
Both have parent `f1b59373a5bdf80f66356704ddfb9b82a5a06b51` and complete
2,726-entry source manifests. Both contain exactly the same common test module
and cfg(test) instrumentation. Their production difference is limited to the
three service Config/Random Arc owners becoming lazy in script.rs/library.rs.

The normal compilation/linking/producer/ownership recipe is inherited from
`lua-completion-event-normal-kit/kit`, itself the reviewed 8cc recipe descendant.
The initial helper used only fixed identity and experiment-label replacements.
The R2 setup repair additionally restores the inherited complete workspace
`cargo fetch --locked` before offline metadata, through the existing owned
`execute()` stage. Removing that one statement recovers the exact R1 build.py;
all remaining template changes have the original inverse byte equality.
All original drivers, Lua bodies, flags, feature closure, local producer preclean,
actual rustc validation, five driver links and nested process cleanup are retained.
The `native` role remains just a recipe label; both services compile the entire
default server/core feature union. No Native-only feature normalization is used.

Checked-in release remains O3, ThinLTO, debug1, CGU1, jobs1, no incremental
build, no CPU specialization and no package codegen override. The fresh core
library, fresh server library and fresh server binary must come from one
successful normal Cargo build. All five original drivers use that same captured
normal closure. All six normal ELF bodies and raw producer/command receipts are
archived only after the original helper and every nested writer have been waited
and their owned groups are absent.

The new combined workflow adds independently recorded O0 correctness and original
TCP RNG stages, and a summary comparison job. Its normal helper invocation and
normal upload contract are checked against the inherited workflow. The whole
workflow is therefore not falsely labeled identity-only. The fetch stage records dependency downloads and failures through the original
nested process ownership, timeout and raw-log mechanism. The metadata, preclean,
normal compiler invocation and driver-linking recipe remains unchanged.

Run 48938001377 preserves the actual R1 failure: both arms passed their O0
correctness step, then offline metadata exited 101 because bumpalo 3.20.4 was
not cached. Neither normal compilation nor RNG ran: normal ELF count 0 and RNG
count 0. Those failed receipts are retained; this setup repair has not run.

The same-runner normal step additionally requires the O0 supervisor's actual
`quiescent=true` output. RNG is scheduled only after the existing normal wrapper
succeeds, then independently checks its nested cleanup receipt. Missing or
uncertain cleanup therefore prevents further writers/services in that runner;
it cannot be hidden by an unconditional `always()` step.

This normal builder itself still builds artifacts only. A separate RNG supervisor
uses its actual verified server body and original unchanged lua_random.py Memory
and sync-group contract. The five benchmark drivers are retained but not run by
these gates. Correctness O0 artifacts and output never stand in for normal O3
artifacts. Preparation has executed zero compilers/products/tests/performance.

Root owns source review, CI publication, actual artifact verification and later
matched full-feature TCP/embedded performance experiments. Neither lazy owner
source reasoning nor successful gates would prove performance acceptance.
