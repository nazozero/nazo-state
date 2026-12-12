# Actual read-only review of the original ordinary panels

The six new read-only jobs in [run 48896545343](https://github.com/nazozero/nazo-state/actions/runs/48896545343) passed the exact original validator after the solely in-memory missing-source-identity correction. Root read all six complete reports and their outcome records. All 1,674 original rows, 2,646 client histograms/summaries and 1,080 durable reopen cells were checked. No product or compiler was launched for this postprocessing; original CI failures are unchanged.

These are negative or mixed performance results, not adoption. Admission request/Write/SET throughput medians are -3.842% / -3.821% against p0 / p1; CPU is +3.997% / +3.969%. Both are adverse in all three paired blocks. Admission TCP4/Memory/SET throughput is -1.730% / -2.595%, also adverse in all three blocks. The source version remains unaccepted.

Lua LRU has an unused-module counterexample to investigate: TCP4/Sync/GET throughput -5.708% / -5.330%, pooled whole-batch P99 +52.899% / +51.125%, and CPU +1.666% / +1.683%; all three blocks are adverse against both parents. This pattern cannot be hidden by separate positive rows, nor does it alone establish the code-level cause. The original same-ELF A/A comparison and every other adverse block remain in the reports/JSON.

The original floor is 1,000 batches per client. Values below 10,000 remain diagnostics; pooled batch P99 is not individual-command P99. Memory/Write/Sync jobs are not pooled, and resource observations precede process teardown. A passed validator or a small number of repeated ratios is not global statistical or architectural acceptance.

The adjacent TimeSeries execution JSON is the exact original 2,785-byte record, recovered through the SHA-pinned read-only artifact inspection. Its normal Cargo stage exited zero and quiescent; the helper then failed JSON decoding before any probe. Revision 2 at a22953e735b788a522636535973ab6ade12b0777 replays that exact raw failure before attempting a fresh diagnosis. No successful two-peer result is claimed here.

## Additional complete, unadopted measurements

- [Exact main/e08 612-cell baseline](main-e08-612.md): severe ordinary-path throughput, CPU and memory regressions remain, with each full-default build retained.
- [Memory route 1,377 cells](memory-route-1377.md): embedded benefits and control regressions; not adopted.
- [Lua compiled-body R2 1,377 cells](lua-body-1377.md): active-script benefits and unused-path costs; not adopted.

Adjacent summaries pin original archives and independent review runs. Global performance/correctness acceptance remains open.
