# Usage components: ordinary paired core gate

This research helper selects 12 ordinary state tests on each of two source arms
and two core feature configurations, for 48 planned executions. It is prepared
source, with no new local compile, product execution, or publication claim.

Both roles start at immutable `9208a473f10795ac6298f92698366687f83a1f9e`.
The common role applies the fixed physical oracle patch. The candidate applies
that same patch and the independent usage-components implementation patch. The
complete staged source tree and complete source manifest must match `frozen.json`
before and after the gate. Neither role includes the Native singleton, service
bridge, metadata shell, or old publication ledger candidates. The existing full
CI workflow and baseline test function bodies remain unchanged.

Each configuration is one bounded owned process group. Its common and candidate
builds run sequentially in two separately created, previously absent targets.
The fixed Rust 1.100.0 recipe uses locked dependencies, no incremental cache,
one build job, O0, no debuginfo, and enabled debug/overflow checks. The full-core
configuration explicitly enables all 11 declared core capability features;
the second removes Search and key-watch while retaining the other nine. These
correctness feature sets are not a claim about the future normal service build.

Each fresh ELF is losslessly retained before testing. Both arms first run only
`component_accounting_records_physical_and_guard_layout`. The pair compares every
printed absolute size/alignment. Any candidate increase is recorded and stops
the remaining tests. Only a completed comparison with no growth permits the
other 11 exact ordinary tests in each arm. Every test and preparation command
must exit zero. Failures and timeouts never count as evidence of success.

The ordinary assertions cover normal insertion, replacement, keep/NX results,
capacity changes, all compact widths, normal TTL reclamation, Access transitions,
restore, table replacement/swap, owner publication order, and historical peak.
Expected physical bytes come from current real allocations and value sizes.
This selected subset is not complete correctness acceptance. It adds no fault,
exception-reproduction, or mutation-control scenario; existing baseline tests
and the complete CI remain intact. The base's separate Lua lifecycle review is
not declared closed by a core-only result.

The reviewed `owned.py` and strict Cargo record parser are byte-identical to
the earlier metadata-shell semantic helper. The runner records all commands,
actual compiler/Cargo versions, actual producer freshness and cfg/profile,
source identity, exact libtest stdout, and ELF bodies. Its outer finally may
delete only the fresh owned target root after the entire owned group is absent.
After that finally, confirmed quiescence permits a stable full evidence handoff;
otherwise only the supervisor-owned `execution.json` is copied, without reading
or enumerating child outputs. The workflow uploads only that completed handoff.

`verify.py` does not import the runner. It rereads the actual version/build/test
logs, source diff and manifests, validates the pair's layout-before-tests timing,
streams all four real ELF bodies, compares compiler/dependency contracts, and
derives the 48-pass total from actual exact test names and summaries. Incomplete
or missing artifacts produce a retained failed verification report.

No benchmark, normal O3 server/driver, PR update, or merge occurs in this helper.
