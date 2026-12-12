# PR #158 diagnostics counter representation experiment

Four independent source objects share bbf4bf8 and identical common oracles.
The original has no production change. Candidates add only Counter's repr:
align(64), C, and C+align(64). No algorithms, features or runtime settings change.

All four actual fresh O0 test ELFs passed the same three concurrency/lazy/reset
oracles (12 executions). The original fixture's first compile failed E0509 and
ran zero tests; the identical repaired fixture is used in all successful arms.
O0 layouts were 288/320/288/320 bytes. These are not performance results.

The helper preserves the reviewed normal build recipe: one default full-feature
release service lib+bin closure, O3, CGU1, ThinLTO, debug1, three real first-party
rustc commands, unchanged original five driver links and six resulting ELFs.
Every job checks out its product as source at the same absolute path spelling.
Only the fixed identity map and workflow matrix expand from two to four roles.
Source/compiler/ELF evidence and failures are archived after process quiescence.
No workload runs in this workflow. No PR ref is updated by it.

Normal TCP and EmbeddedCommands controls, enabled diagnostics and active Lua,
durability and resource measurements are still required. Smaller measured layout
or fewer shared cache lines alone cannot justify adoption. The alignment arms
add 512 bytes per initialized command's sixteen-counter array; disabled commands
retain the existing lazy allocation contract. Linux 64-byte line observations
do not establish every supported architecture's cache topology.
