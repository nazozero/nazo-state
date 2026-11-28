# Space–time research: stage 1 complete, broader research open

Updated: 2026-11-29 (Asia/Shanghai).

- Research issue: <https://github.com/nazozero/nazo-state/issues/5>
- Draft research PR: <https://github.com/nazozero/nazo-state/pull/10>
- Branch: `research/spacetime-model-20261129`
- Fixed production baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`
- Required compiler: **Rust 1.100.0** (not floating stable).
- Main has not been merged. Production `src/` and the root Cargo files are unchanged.

## Stage result

The independent hypothesis/falsification/measurement stage is complete. It ends
on checked mathematical and experimental evidence, not an elapsed-time or
partial-implementation criterion. **No new general unified storage algorithm or
full-engine performance breakthrough is established.** The broader research
program remains open in #5.

Supported findings: a restricted scalar-prefix impossibility; conditional sparse
discovery benefit with higher shortening cost; persistent stale-leaf scan debt;
known shared-lease savings under a strict shared-update contract; a shorter fused
singleton representation; and separate concurrent-repair, borrow-lifetime and
durability proof obligations.

No other parallel research track's candidate outcomes were read before freezing
this first-round work. Do not reinterpret the initial trials using later source.

## Read these files to resume

1. `REPORT.md`: complete stage findings, evidence, decisions and limitations.
2. `candidates.md`, `model.md`, `factorization.md`: original hypotheses, proofs,
   assumptions and counterexamples.
3. `prior-art.md`, `baseline-audit.md`: primary sources and fixed-baseline code.
4. `prototype/README.md`: exact component APIs and reproduction commands.
5. `review.md`, `results-review.md`, `final-results-review.md`,
   `factorization-review.md`: independent code/model/data review and corrections.
6. `results/validation.json` and the manifests/trials below.

## Frozen measured evidence

| Dataset | Source commit | Trials | Status |
| --- | --- | ---: | --- |
| `results/components/` | `beb66218b8b0ede5d3619b82b5ab6bbf7d27964a` | 490 | Initial diagnostic comparison |
| `results/cohorts/` | same `beb6621` source | 40 | Initial lifetime layouts |
| `results/strengthened/` | `36367bb76f39c442255c6cd2c212ca1cd66927bc` | 520 | **Final expiry comparison** |
| `results/strengthened-cohorts/` | same `36367bb` source | 50 | Intermediate shared layout |
| `results/minimal-cohorts/` | `7ae9493afe1af0db9b8464ea41007cb502fcfdd2` | 50 | **Final lifetime comparison** |

Total: **1,150 successful measured trials**, five repetitions per case, compact
result/provenance files about 250 KB. No timed experiment remains running. All
payload arrays, raw traces and build products are reproducible and excluded.

Final validation: 22 unit tests plus four independent differential tests; 112,344
bounded histories; 36,864 mixed random steps across five expiry representations;
12,288 singleton lifecycle steps; all-target Clippy; smoke matrices; independent
statistics/outcome review. The fixed production baseline separately passed 45
all-feature tests, with three ignored subprocess entrypoints.

Executed-code PR CI passed at `7ae9493`:
- Rust 1.100.0 research: <https://github.com/nazozero/nazo-state/actions/runs/46172616300>
- Repository CI: <https://github.com/nazozero/nazo-state/actions/runs/46172616305>

For the final documentation head, consult the PR's current checks and the latest
checkpoint comment in #5. Earlier timing drift means cross-round wall-time
ratios are not controlled causal comparisons.

## Exact next research actions

1. Restore this branch and read the files above; retain the original baseline.
   Do not rerun completed benchmark matrices without a concrete new question.
2. Continue **#12** (<https://github.com/nazozero/nazo-state/issues/12>): first
   specify concurrent sweep observation/linearization and preserve baseline
   guard safety; enumerate the stale-bound `3 -> writer 5 -> cleaner 100`
   interleaving and subsequent sweeps. Develop an explicit change witness or
   exclusion protocol, model-check earlier insertions/renewals/repairs, and only
   then measure the synchronization cost against native baseline semantics.
3. In #5, investigate bounded physical cells only if their overflow/split/movement
   costs and native-value borrowing contract are specified. Use GlobalFlat and
   the deadline-only heap as strong references. Reject any claimed bound that
   silently substitutes resident length for HashMap capacity or drops stale work.
4. Continue **#11** (<https://github.com/nazozero/nazo-state/issues/11>): define
   TTL-only updates for native non-Clone values; independently prove durable
   renewal replay without prematurely discarding the original value.
5. For dynamic lifetime groups, explicitly count membership splits, per-member
   overrides/rebinding and atomic publication. Static group results are not the
   needed evidence for that larger API.
6. Each independently useful step must be committed/published and linked in #5;
   save a recovery checkpoint before expensive operations. Keep small complete
   aggregates and seeds. Obtain independent review before any proposed main merge.

## Recovery commands

```sh
git clone --single-branch --branch research/spacetime-model-20261129 https://github.com/nazozero/nazo-state.git
cd nazo-state
git status --short
git log -10 --oneline
cat research/spacetime/STATUS.md
cargo +1.100.0 test --manifest-path research/spacetime/prototype/Cargo.toml --locked
```

Use clean checkouts of each manifest's source SHA for a strict reproduction.
No previous conversation, shell state or generated dataset is required.
