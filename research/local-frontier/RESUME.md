# Recovery

## R0 — restored and independent branch established

Parent `94f52885509d9a7ae08798ee3c8f7d790ca2bac7` is the latest #33 checkpoint.
Read the parent `research/native-lifetime/RESUME.md` and final disjoint frontier
note; its old C1–C4 campaigns are complete and must not be rerun on recovery.
The new branch is `research/33-local-frontier-round6`; all new work is under
`research/local-frontier/`. Production/main `306d40af` is untouched.

Verified compiler path in this workspace:
`/workspace/scratch/2e9d55551e95/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin`.
Available dependency cache: `/workspace/scratch/d692b3b2d8c8/toolchain/cargo`.
These absolute paths are environment-specific replay aids, not repository deps.

Parallel tasks: contract/prior-art/F-Q audit; permission and delayed-installer
proof/model; same-layout/Baseline full native benchmark. No measurement has
started. R0 only records the hypotheses in README and experiment contract.

Next: independently check the local permission protocol and ownership/unwind
paths, implement the native prototype, validate complete callback/owning-return
semantics, then freeze source before the first real timing. Keep raw compact
results, source/binary bindings and failures. Do not merge main.
