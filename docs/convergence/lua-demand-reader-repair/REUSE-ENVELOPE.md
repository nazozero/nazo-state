# Session D: immutable input reuse and separate host clocks

The original study remains `7e98d1d499cf23cafb4a4dce5ac444403b744f27`, run
`48839008374`, artifact `16555642139`. Its first PING completed but its reader
failed, leaving one partial row, zero accepted measurement cells, and no AB.
The corrected tool tree starts from the separately accepted lint-maintenance
tree. Its Rust source is not relabelled as the source of the original ELF.

The new execution envelope binds the exact original archive, raw manifest,
and original AA metadata. It validates the old source, link inputs, public
test receipts, and build completion against the **old host's** panel start.
It neither reads that failed row as a new sample nor changes any old timestamp.
Recursive reuse is rejected. A separate source-only view checks both compiled
arms without claiming that the original run executed AB.

On the new host, the independent compiled-input gate must actually finish
before `artifact_reuse.verified_ns`, which must precede contract observations.
Its dynamic receipt is retained and hashed. Its two reviewed source files have
fixed byte/hash identities. The gate must rehash the complete original ZIP and
verify four measured ELF bodies, ten Rust runtime library bodies, and four
public exact executions. Original public test ELF bodies were not uploaded;
their absence remains explicit. Their actual compile inputs and execution
stdout are audited, with the shared runtime bodies independently rehashed.

The gate's compiled-identity sidecar must match the old manifest. The new
manifest may relocate only the four executable paths; source, runtime paths,
features, codegen, public test provenance, and fingerprints remain identical.
The seven common Rust driver files must match their original compiled-input
hashes. New-host records cannot masquerade as fresh Cargo/link/public-test
executions. The new ledger starts independently and never adds old build CPU
or old clock values to runtime lifecycle costs.

Before fresh AA, a separate SMOKE runs all 54 logical cases in both arms once.
Its phases, five-second and 10,000-command steady floor, and 30,000-arrival
activation trace are unchanged. The reader streams all 108 rows, checks raw
report hashes and command evidence, and runs the complete per-cell validator.
The smoke summary exports validation status, identities and hashes; it exports
no comparative metrics or quality verdict. Partial smoke cannot be accepted.

AA and AB validation rereads that complete smoke evidence instead of trusting
its success flag. The smoke analysis must finish before performance observations.
AB still requires the same invocation to reconstruct the complete fresh AA and
all original order-stratified gates. Both panels bind the same original inputs,
compiled gate, private receipts, topology and smoke analysis. No old prefix or
SMOKE result enters AA/AB pairing.

The new envelope controls cover cross-host clock separation, old-host ordering,
recursive reuse, altered origins, absent/mismatched bodies, overclaimed test
ELFs, auditor source/log mutation, incorrect path relocation, modified Rust
inputs and forbidden new-build claims. Three stream controls generate complete
synthetic 108-cell reports one at a time, including the original arrival and
sample floors. Only report/log I/O is mocked there; the result validators run.
Separate retained-original tests cover actual first-driver bytes and historical
partial rejection. These Python controls are not a real product smoke or a
performance result. The complete actual gates must still execute remotely.

The initial 21-control prototype log is retained as history. Its new test filename
collided with another agent's orchestrator controls before commit; the final
envelope controls were restored under the unique `test_lua_demand_reuse_envelope.py`
name and rerun (24 tests). That historical log is not used as proof of the final
test source. Final combined controls retain their actual source hashes separately.
