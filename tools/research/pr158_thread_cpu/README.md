# A: thread CPU checkpoint backend

The production leaf changes only Linux/Android's counter backend. Sampling
frequency, default off-CPU enablement, nested ownership, slow-log thresholds,
failure handling and all other platforms stay with the existing code. A failed
thread-clock call falls through to the original getrusage implementation.

The common three tests run real counters on both source identities, with full
and minimal features, in O0 and explicit O3/LTO-off/CGU128. Full cells also reuse
the original public diagnostics oracle over RESP2/3 and Memory/Write/Sync.
Every command, build, feature list, ELF digest, exact result and public response
is retained in the CI artifact. Separate target directories prevent a fresh
artifact from standing in for a candidate compilation.

The gate verifies the actual first-party rustc commands for optimization level,
debug info, LTO state and optimized CGU128, and independently verifies Cargo's
executable profile and assertion policy. Four synthetic Python controls check
profile drift rejection and failure retention without invoking Rust or a service.
Public-protocol results are atomically checkpointed before and after each case.
Each case's original server log stays in the artifact directory; a hard stop
leaves the current case explicitly incomplete and preserves earlier completed
case observations.

Thread CPU clocks and rusage both describe CPU consumption, but kernel accounting
and sampling points can differ. The two-microsecond bracket is a test on the
observed kernel, not a portable numerical promise. A threshold-edge off-CPU
event can change with sampling precision. The denied-clock fallback is preserved
in source; this gate does not claim to have injected a syscall denial.

No performance result exists at registration. Neither syscall count nor a
passing semantic gate establishes a speedup. Adoption requires a direct paired
default ThinLTO/CGU1 full-feature result, with ordinary and Lua paths retained.
The branch-specific ci.yml push filter belongs only to this research tool tree;
it is not part of the production leaf or the PR's required checks.
