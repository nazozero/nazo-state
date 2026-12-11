# TimeSeries no-Lua peer diagnosis, revision 2

R1's normal full Cargo build completed with exit zero and a quiescent process group, but the diagnostic consumed every nonempty stdout line as JSON and failed before any service probe. Its original failed execution and ZIP are retained unchanged.

R2 changes only Cargo output classification. It accepts Cargo JSON objects and explicitly retains version-prefixed verbose build-script output; unrelated text or malformed messages still fail. Before any new product execution, a read-only replay on the exact R1 raw bytes must reproduce the old parser failure, validate the new parser, verify the full three-product normal-record feature/freshness roster, and reject malformed controls. The replay prints the actual annotation roster. It cannot verify unavailable old ELF bodies.

The two-peer probe, product source e08, normal O0 correctness profile, feature expectations, AUTH/ACL/large timestamp/LATEST/DB7/error semantics and ownership cleanup are unchanged. R2 builds fresh independent full and reduced targets and retains a new result separately. Neither an original helper failure nor a completed counterexample is a passing product contract.
