# Recovery entry

## Frozen starting point

- Tracking issue: https://github.com/nazozero/nazo-state/issues/33
- Branch: research/round4-hardware-local-seal
- Parent: 35379f847c97405391c0cd38ada2b287a19476a8 (Issue #25 C11)
- Source entry: research/local-residual-publication/prototype/src/seal.rs
- Exact compiler: /home/agent/.cargo/bin/cargo +1.100.0
- Current stage: C2, proof and candidate sources frozen before first timing campaign.

## Hypotheses and bounded next actions

H1: the diagnostic parent state-machine interface carries meaningful scalar
CPU cost independent of its algebra. Compare same SC semantics with straight
line collection/decoding, degree-one single-load specialization, direct atomic
and lock baselines. Do not attribute all improvement to new mathematics.

H2: serial-writer Release installation and Acquire first collection may make
matched double collection a coherent writer-prefix without SC stores. Prove
with happens-before/write-read coherence, test explicit invalid weakened
variants, and preserve no-wrap/one-writer requirements. No performance claim
or accepted weak-memory protocol before independent proof review.

H3: the kernel parameter should minimize cache-line support, not installed
cell count. Derive an exact line-aware objective, retain a counterexample to
cell mode optimality, implement a fixed small group. Charge group discovery,
preparation, reads, stores, retry and shared hot-line costs.

H4: finite generation reset requires observation of quiescence or prevention
of new readers. Silent paused readers + unchanged reuse rule is unsafe. Native
borrows require independent lifetime evidence. Add finite models before unsafe
code; do not infer reclamation from scalar snapshot validation.

H5: sync-before-publication should be examined as a crash cut-point protocol,
including precommit installs and later implicit folding. A durable intent with
commit before in-memory publication may be recoverable; exact failed-sync and
panic behavior must be declared. Crash models are not durable-engine tests.

## Execution budget and evidence

Before each costly run, save commands/source/budget and commit/push this entry.
Initial verification commands each capped at 60 s; initial timing process at
60 s, full campaign at 5 minutes with short runs and three repeats. Preserve
small summaries, hashes, counterexamples and replay scripts; no large traces.
Virtualized CPU and PMU/affinity limits must be recorded. Timing overhead and
uncontrolled load can dominate; results are exploratory on the observed host.

## Next exact command

Add executable minimal scalar/group harness, run exact Rust tests and inspect
optimized assembly. First reproduce the parent focused gate:

    PATH=/home/agent/.cargo/bin:$PATH python3 research/local-residual-publication/verify.py --out /tmp/nazo33-parent --focus-seal

Do not rerun large unrelated mathematical searches. Do not inspect #19 live.

## C2 source freeze

Parent focused gate: ten commands passed. New crate: 21 tests passed; earlier
Clippy pass preceded the last quiescent-rebase tests, so rerun exact final lint.
Prefix model: three finite reads-from spaces; all-Release accepted projections
are prefixes, seal-only/Relaxed controls exhibit nonprefix witnesses. This is
not a complete weak-memory model checker. Native bridge pays lock/Arc costs.

First timing campaign (after optimized build and exact-source lint):

    python3 research/hardware-local-seal/scripts/run_campaign.py

Runner will execute primitives/scalar/groups/native and 1W1R/1W3R hot/uniform
tracks, three repeats, subprocess timeout 60s, total budget 300s. CPU0 main and
CPU1..3 readers pinned by taskset. PMU cycles attempt was denied; no hardware
coherence counter claim. Sequential throughput pass has no per-operation
clock; latency has a separate sampled pass. Threaded runs are saturated, so
writer/read rates must be reported jointly. Do not interpret unequal offered
write load as a controlled-latency comparison.

A pre-run independent review corrected the old noncoprime key stride (which
visited only one third of two domains) to 104729, coprime to all tested sizes.
Mixed group inputs now use per-member deterministic mixing; their generation
cost is charged equally. Retain this failure as experimental-design evidence.

## C3 recovery: cost model feedback and rejected measurement

The initial 705-row campaign is rejected as comparative performance evidence:
LTO removed the Sequence baseline's unescaped stack atomic operations. Keep
`results/rejected-campaign.json`, not the discarded invalid bulk. Per-operation
receivers now escape through black_box uniformly. An independent disassembly
audit verifies 2 version+7 payload loads and 9 writer stores in the actual K7
benchmark loop. Repeat all timings from the next fixed checkpoint.

C3 adds explicit epsilon selection (same logical request, different physical
representative), a same-allocation 24-member 15-store/3-line versus 11-store/4-
line control, and saturated plus nominal-200k/s line workload. The fixed rate
is checked by achieved writer throughput; unscheduled VM time can create
catch-up bursts, so nominal pacing is not a production open-loop SLO test.

Durability: full intent append + successful sync precede any Repair creation.
Failed append/sync retires the writer; recovery allows a complete unacknowledged
intent but never loses an acknowledged one under the declared journal model.
Negative controls preserve commit-on-Drop after failed sync and appending after
a damaged log tail. Real File sync is a smoke test on this VM, not a power-loss
experiment or a namespace durability proof.

Commands after C3 push (all capped):

    python3 research/hardware-local-seal/scripts/verify.py
    python3 research/hardware-local-seal/scripts/run_campaign.py
    timeout 10s research/hardware-local-seal/prototype/target/release/adversarial conflicts2
    timeout 10s research/hardware-local-seal/prototype/target/release/adversarial conflicts4
    timeout 10s research/hardware-local-seal/prototype/target/release/adversarial paused
    timeout 10s research/hardware-local-seal/prototype/target/release/adversarial memory

No timing interpretation until full receipt, pin success, actual binary and
source hashes, and independent output review have been checked.

## C4 data checkpoint and one targeted follow-up

Corrected campaign complete: 18 subprocesses, 259 conditions x 3 = 777 rows,
36.4s; source e7817ec and actual audited binary 6963f969... bound in receipt.
Independent measurement review accepts only exploratory interpretation. All four
adversarial processes passed. Keep writer and reader rates paired. Reader
aggregate throughput inverse is not per-operation latency; writer Pxx=0 is
unsampled, not zero latency. Temp file smoke was on /tmp tmpfs.

Concrete remaining measurement risk: 120ms paced cases did not reach exactly
the same actual write rate, and P99.9 ranges are noisy. Freeze and run a single
longer-window follow-up, reusing the exact binary and eight line cases, three
1s repetitions (about24s, each process30s cap). This checks persistence of the
observed pattern and actual rate; fixed case order/catch-up bursts/VM limits
still prohibit a formal causal claim. Do not rerun unrelated benchmark tracks.

    python3 research/hardware-local-seal/scripts/run_line_followup.py

Afterward write the final report, source-bound selection tables and a final
integrity audit; no code changes or optional broad retesting are needed.

## Final recovery state

- Parent source: 35379f847c97405391c0cd38ada2b287a19476a8, unchanged.
- Measured code: e7817ec3de33b4545d87cc2f4b64adbbe0f83722 (C3).
- Corrected data checkpoint: 6354ac99f9e03fa70b13af2e8a6de7831d742f91 (C4).
- Longer follow-up complete: same binary, 3 x 8 cases x 1s, 48 rows.
- Final report: REPORT.zh_CN.md. Main remains unmerged.

The long-window hot-row paced case has near-200k/s actual writer rate and
P99.9 medians 130ns versus 246ns for 15-store/3-line versus11-store/4-line
representatives. P99 reverses (82ns versus 73ns); do not claim all-tail victory.
Whole-snapshot P99.9 ranges overlap, and the early saturated case reversed.
These remain exploratory because topology, PMU, arrival bursts and fixed case
order are not fully controlled. Do not turn them into engine comparisons.

Next research priorities are report section 8: preparation cost, reader physical
footprint, native acquisition, conflicting writers, online generation reuse,
and actual persistent-media/weak-memory hardware gates. Each needs its own
frozen hypothesis. No new timing runs are pending in this session. To review
this checkpoint, verify artifact hashes via results/final-audit.json and read
the independent proof/measurement/final review files; avoid rerunning broad
benchmarks merely to regenerate documentation.
