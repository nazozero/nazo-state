# Admission cold-summary assessment — HOLD

- Parent `3737fc35c8efe0d2ec1b2baa2989c8ba59e11959`;
  tree `ad1ba607171d26c909f746cb6d6ece449edf5fd8`.
- Decision: preserve this source draft; no product build, performance
  experiment, CI or adoption. This is a static architecture choice, not
  a measured performance rejection. It fails this round's priority of leaving
  no extra ordinary-path cost after capabilities are disabled.
- Full-feature dormant Pause loads 5→1; both executing SeqCst stores remain.
  After first UNPAUSE/MONITOR/role/slot/Lua/other admission control, ordinary
  commands permanently gain one SC load/branch. MONITOR and Drop unchanged;
  Native direct storage gains nothing. Nine cold publication entries gain an
  obligation; the summary is never reset.
- Pure SC model: 4 controls PASS (0.037 s). First publication, already-used
  state and two-publisher handoff have 0 overlaps across 42/42/77 completed
  orders. Deliberate unmarked/reset/read-before-announcement variants yield
  10/44/32 overlaps. This finite SC model is not a Rust weak-memory proof.
- Three added Rust semantic tests are uncompiled/unexecuted. Formatter was
  unavailable (exit 127); no toolchain installed. Original parser/Lua/F/terminal
  controls unchanged; old retention `89116c0d` remains rejected by existing
  run `48950493631` evidence, referenced without re-execution.
- SHA256 identities:
  - `candidate.patch`: `51c4a28249bc891fb4362862eb06c1149308d77a19cf2a6fb2bc8a1bb60daab3`
  - `model.py`: `e2e5f86628cc595f19e5636a2a0cd0c75c5ad951706bdfeb862276bea8cb31ef`
  - `model-results.json`: `8fec93004cff4029c82854283a2832291ba1f19e6eb6c3244df089274abd0002`
  - new `cold_summary_tests.rs`: `3e29ec34df3a3127fde59898327b023395d06f59b690e52abb1b86273f99978e`
  - changed `pause.rs`: `7f49b8e81a35e4263d9e92337eab78e391a8701a4fd34e0a8e527a631f15f7aa`
- Independent static review permits preservation as HOLD only. No work is
  queued on this leaf. An isolated research branch may retain the draft evidence. Reopen only
  for a concrete protocol change addressing the permanent warm-state cost.
  `REVIEW.md` contains the handshake/registration argument and exact scope.
  The source-only patch is native Git `--full-index --unified=0` output; apply
  to the parent with `git apply --unidiff-zero candidate.patch` if ever needed.
