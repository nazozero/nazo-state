# Session C dispatch_id study checkpoint

- Baseline: `3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a`.
- Product: `593384296395e922392b1c5e895fc769dee1e842`; tree `dbfc0b8d4d255983c5ce4052f62194ef68f5db9b`. Native Git verified its sole parent is the baseline and pinned all eight production blobs. The study branch was fast-forwarded to this already-public product; research remains uncommitted. No product compilation, service, performance run, new commit or push has been performed here.
- Study branch: `research/pr158-session-c-dispatch-id-study-20261212`.
- Inherited controller, oracle, builder, wire and resource wrapper source: S3 `be30233ce3c15eaba5f781ef75b221a08d4a3e48`. The ordinary 12 case definitions are inherited directly from S1 `99fb708241bee56d335e764388159dd0a5c48365`. Files were transferred by executor-native `git show`, without downloading old artifacts.
- The four helper files `effects_oracle.py`, `driver_build.py`, `boundary_wire.rs`, `build_resources.py` remain byte-identical to S3. The original Embedded driver remains the pinned `a5f2d4a4d112bab4f4f2f9bc4e7e3f97eb2e1a19` source, SHA256 `e2d42b83856e6f37f72d14ef033d10d10e4a98c1cece45b1d966e5ae7eadcb75`.

## Accepted and rejected conclusions

- P5 is not rerun or adopted. S3 run `48948986221` completed 144 windows with 8/9 qualified cases; both Embedded GET surfaces had four adverse throughput/CPU pairs. Those counterexamples and the S3 Write disqualification stand unchanged.
- New product mechanism: one fixed Native identity for integer dispatch and metadata; no Cell or additional OR-name selection. Only the eight declared server production paths may differ, with the source-manifest exception. `UNFROZEN` product/tree pins are explicitly rejected by the controller.
- New protocol fixes the observation model prospectively: Write/write-group directly serves on the main task, measured from `/proc/PID/task/PID`; Memory/Sync uses named `nazo-io-*` workers. Timed Write requires actual main-task CPU activity, never process CPU as a substitute.
- Memory/Sync TCP4 requires two active named workers and two observed physical endpoints. The endpoint gate is newly explicit; S3 recorded this set without gating it. These snapshots are not a complete scheduling trace. TCP1 now requires at least one active named owner; S3 allowed zero observed active workers for TCP1. The short group preflight does not require a positive task tick delta.

## Frozen panel and evidence boundaries

- 21 cases, maximum 336 windows: 19 Memory/Embedded cases first (304 windows), then two group cases (32 windows) only if the unchanged stopping rule permits expansion. Four AA and four AB pairs per case, order AB/BA/BA/AB; no retry, trimming, pooling or AA subtraction.
- Each client requires 10,000 batches, 3-second target and 15-second driver cap. Original whole-process CPU, whole-batch P99 and live RSS/PSS scopes remain. One native ARM VM, two physical server cores and two separate client cores, maxclients16. Workflow timeout 90 minutes; controller deadline 5100 seconds reserves evidence-retention time.
- Both default builds retain the actual Cargo/rustc gates. Embedded links immediately against the exact corresponding core/service rlibs and ordered final-bin `-L` paths. Common eight-case oracle bytes and group `preflight_only` witness remain inherited.
- `--check-plan` passed at `2026-12-12T09:15:33Z`: inherited Cargo readers 2 positive/15 rejected, ELF readers 2/5, link readers 2/10; fictional reactor snapshots 8 positive/12 geometry rejections/3 identity-or-mode rejections; plan rejects 12 mutations, scheduler verifies 304+32 windows and AB/BA/BA/AB, stopping controls 3 positive/5 negative. Only pure Python controls ran after the product was pinned.
- Independent static reviews found no remaining blocker. The sole functional review correction was the TCP1 zero-activity gap, now fixed and covered by Memory/Sync quiet-task controls. Four helper files and 40 inherited controller functions remain byte-identical to S3; no old artifact or sample was reprocessed.

## Next action

1. Product ordinary CI `48956405417` completed success, attempt1, head `593384296395e922392b1c5e895fc769dee1e842`, updated 2026-12-12 09:29:45 UTC; root and independent metadata review confirmed16 success/2 skipped. This is the source gate, not performance acceptance.
2. Root owns source-manifest updates, publication and launch of the one new-product study. Preserve negative/partial results; no automatic adoption.
