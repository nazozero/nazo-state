# Independent persistence cost research

Issue: https://github.com/nazozero/nazo-state/issues/49
Branch: `research/persistence-minimum-cost-20261130`
Base: `306d40af3cbf2fa591ddc7735064078ce2000903`

The frozen baseline contains the five production Rust modules from that exact
commit. Only its package name and absent README metadata differ. It is compiled
in the same benchmark binary as the candidate; no alternate durability mode is
used. Rust 1.100.0, Edition 2024.

Inherited contracts: sync before publication, atomic transaction frames, fail-stop
after uncertain I/O, strict corruption rejection, durable file-and-directory
checkpoint replacement. See the root `docs/semantics.md` and
`docs/persistence-review.md`.

Initial candidate: combine the existing frame header and payload in vectored I/O
without a payload copy or log-format change. Partial writes, interrupted syscalls
and zero-progress writes require explicit handling. No performance claim yet.
