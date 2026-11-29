# Failures, corrections, and final gates

No successful formal performance observation was retried, replaced, or dropped.
Negative performance findings are in `NUMERICAL_AUDIT.md`, not classified as test
failures. This register records separate preparation and correctness failures.
The earlier campaigns have an additional disclosed host-coordination limitation:
other studies initially did not use the shared lock. See `../COORDINATION.md`;
numerical verification is not evidence of host isolation or causal timing gains.

| Item | Observed failure | Disposition / retained evidence |
|---|---|---|
| Initial C1 preflight | Source-stability assertion stopped the preparation after a queued build while inputs were still being edited | No benchmark row. `preflight-c1-first-build.log` retains the build output; a separately named frozen preflight completed 136 configurations, `preflight-c1-receipt.json` |
| C1 CI | Rustfmt shape in a newly added native test and Clippy's manual range-pattern lint in the harness | Corrected before C2. Original runs [CI](https://github.com/nazozero/nazo-state/actions/runs/46284303826), [TTL workflow](https://github.com/nazozero/nazo-state/actions/runs/46284303927) remain visible |
| First local release test build | Shared workspace ran out of disk | `release-disk-full.log`; only reproducible own build outputs were removed; later `release-tests.log` records success |
| C2 CI | The last shell `for` loop in the research smoke step lacked `done`; all preceding native/payload checks ran | [Original TTL run](https://github.com/nazozero/nazo-state/actions/runs/46285808736); shell block corrected and all workflow blocks checked with `bash -n`; final C3 run passes |
| API-only all-features debug build | LLVM output and query-cache writes failed with ENOSPC; earlier fmt/Clippy/no-default gates had passed | `api-only-tests-disk-full.log`. Own reproducible root target moved to available scratch; only interrupted all-feature debug/release gates rerun, both pass in `api-only-tests.log` |
| Initial two-workload external tiny diagnostic | Output directory creation encountered ENOSPC before any child measurement started | No measurement row was produced. Only the component's reproducible debug target was removed. The final three-workload diagnostic has a separate complete 36-row receipt |

The C2 preflight completed 116 configurations (`preflight-c2-receipt.json`).
The final external component passed fmt, strict Clippy, five unit tests and
release build with identical before/after source maps
(`external-query-verification.json`), then completed 36 tiny diagnostic cases
(`external-query-smoke-receipt.json`). These small runs are correctness
diagnostics, not additional timing evidence or repetitions in a formal median.

Final production and harness source is frozen at
`30c0b49348c69b36f74a5bd006098730a9633ca1`. All four remote workflows on that
commit passed: main CI, Round 7 complete baseline paths, TTL minimum-cost
research, and CPU diagnostic. `c3-ci.json` records the exact run URLs.
The diagnostic workflow's success does not certify PMU access, topology,
physical core exclusivity, or a production latency SLO.

Final source extraction is independently checked in `../ADOPTION_REVIEW.md`.
The F7 adoption patch is checked and actually applied in an isolated temporary
directory, and every resulting file matches the final source
(`adoption-patch.json`). Final API-only throughput numbers, if quoted, come
only from the separately completed external C3 campaign, never from C1/C2.
