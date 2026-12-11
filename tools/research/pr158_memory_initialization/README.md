# Same Manager memory policy publication

Status: independent correctness candidate, not adopted and not a performance result.

The common source adds five tests against the real native ByteStore access
configuration. A small Engine adapter pauses at the `configure_access` boundary
before forwarding the real mutation. Both arms pause after initialization has
selected its policy. The existing options mutex is inspected only to choose a
legal deterministic schedule: an unowned publication lets a second caller finish
its initialization and CONFIG before the stale initializer resumes; a publication
owned by initialization makes that second caller follow initialization. Both
callers use the real embedded entry order: initialize, then execute a command.
The oracle compares actual native policy, Manager options
and limit, retained data and TTL after both operations finish. It does not replace
the native policy implementation with a model.

The parent must execute one failing test with the specific stale-policy marker.
The candidate must execute the unchanged test successfully. Four positive controls
cover retry after failed initialization, rejected CONFIG without publication,
the completed initialization path while the options mutex is held, and CONFIG
before first initialization. Three inherited embedded tests additionally cover
RESP2/3, Memory/Write/Sync, TTL and access frequency, Lua when compiled, EXEC and
deferred reclamation.

The product delta holds the existing options mutex through the first native
configuration and publication, rechecks the OnceLock inside it, and uses the same
owner for CONFIG. The already initialized path retains its single OnceLock check.
No fields, atomics, allocation, or new mutex are introduced. The native store's
independent runtime ownership contract is unchanged and is outside this oracle.

## Frozen execution

`pair.json` contains the actual immutable remote parent/candidate and common oracle
blob. The four CI cells are full/minimal features by O0/O3. Both explicitly use
LTO off, CGU128 and debug0; neither is the default ThinLTO/CGU1 performance profile.
Each arm uses its own empty target directory. The gate rejects a fresh cached
service artifact, wrong features or actual compiler codegen/debug/LTO/assertion
settings, missing exact tests, a parent
failure with another reason, or changed source identity. It records commands,
compiler output, actual features, source trees, complete logs, SHA256 and copies
of the executed test binaries. Partial evidence is uploaded on failure.

Each cell requires 16 executed tests: eight per arm, including one observed
parent counterexample. Across four successful cells that is 64 executions,
four expected parent failures and 60 positive results. These counts describe
top-level tests, not each internal RESP or durability case.

The research branch's `ci.yml` excludes only its own exact push branch to avoid
repeating the unrelated 13-configuration workflow. This infrastructure delta must
not be included in the product leaf or final PR.

Reproduce on a full native Git checkout with Rust 1.100.0:

```sh
python3 tools/research/pr158_memory_initialization/run_gate.py --features full --profile debug --output /tmp/memory-initialization-output
```
