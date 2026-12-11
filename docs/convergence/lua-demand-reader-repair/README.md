# Session D: actual first-run settings reader repair

The immutable study `7e98d1d499cf23cafb4a4dce5ac444403b744f27` ran as
GitHub Actions `48839008374`. Its original artifact is `16555642139`, ZIP SHA256
`97b70c83dc6267452716157bbf935b303e826b9f10c95d99dbb2953f2929c365`.
The isolated inspection `48847522485` retained the small originals here after
checking the complete original archive and its members.

The first cold/embedded/memory/PING driver exited 0, verified its PING and native
state, and returned `status=ok`. The collector then rejected its settings:
the driver emits `start_lead_ns=20000000` for every family, while the reader
compared the entire dictionary directly to `protocol.settings`. The exact lead
value is already frozen in `protocol.families.activation.start_lead_ns`.
The synthetic fixture had copied the same incomplete `protocol.settings`
dictionary, so it failed to represent the actual serializer.

The fix constructs the complete expected dictionary from those two existing
protocol sections and retains exact equality. Unknown keys, missing keys,
changed values, and unverified replies remain errors. The fixture now spells
out the actual eight serialized fields. The new regression reads the retained
original bytes rather than generating another matching fixture.

The original panel remains **partial with zero accepted cells and no AB**.
It contains one real PING ACK; it is not a zero-command run. The offline
diagnostic changes only a deep copy's outer status to `ok` to exercise all
remaining validations. That prospective copy passes the complete cell reader;
the historical row still fails. This does not resume the run or convert the
observation into a valid AA sample.

This change does not alter the protocol, product sources, Rust driver, sample
floor, timing windows, order, gate thresholds, or original failed evidence.
Original log and JSON files are byte-for-byte copies. The recorded regression
is Python-only; no Rust compilation or product experiment runs locally.

The corrected tool branch starts from the separately accepted lint-maintenance
tree `3d9b7bc20d9a9f5ebe1b98c4da3f7c25853806c2`. This repair adds no Rust change
relative to that base. The measured ELF origin and its seven driver sources
remain the original `7e98d1d499cf23cafb4a4dce5ac444403b744f27`; the maintenance
tree's one-line `as_chunks` change is not relabelled as their compiled source.
The original 134 analyzer controls plus five retained-body regressions passed
(139 tests, 1.732 seconds). Their three Python sources are byte-identical after
the native transfer to this corrected tool tree; the source receipt retains
the earlier worktree's exact input hashes rather than rewriting its history.

Reusing the original measured ELFs requires a new isolated execution with
explicit archive/member/source/build/public-oracle provenance and a fresh
complete AA before any AB. Original-host monotonic build timestamps cannot be
compared to a new host's clock or rewritten as new build evidence. A repair of
the reuse envelope must retain the old provenance separately. No performance
claim follows from this reader repair or from a prospective serialization
smoke test.

The exact original job log retains six trailing-space lines. The first staged
`git diff --check` output is retained; the source/documentation whitespace gate
passes with that immutable raw log and the raw check output (which quotes the
same lines) excluded. No raw log bytes were cleaned.
