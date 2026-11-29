# Recovery

Issue #34; branch `research/34-cache-line-orbits`.

C0: fixed parent evidence, physical cost contract, hardware audit.

Next: finish exact local descriptor prototype, independently verify every transition and key collision semantics, freeze source before benchmark, run small working sets first. Then iterate the representation using measured costs.

The exact compiler is `/home/agent/.cargo/bin/rustc +1.100.0`, commit `0ef1bc386059596dada8fb65b50425aab2ea637a`. Its path is environment-specific; use rustup on other machines.

Parent artifacts are read with `git show <frozen SHA>:<path>`. Production source is left at the baseline. Do not confuse `Cargo.toml` production minimum 1.95 with this research's exact 1.100.0 execution requirement.

No automatic main merge. No infinite background job is implied by a saved checkpoint.
