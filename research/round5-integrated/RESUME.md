# Resume checkpoint C0

Issue #37; branch `research/round5-integrated-state`; baseline `306d40a`.

Initial source inventory is frozen. Three independent reviews cover representation
compatibility, visibility/lifetime/durability and actual hardware admission.
The first candidate is a joint routing/minimum-deadline witness pair. It is not
yet a verified integrated implementation and no timing result exists.

Next: implement and verify `prototype/src/joint_cell.rs`, the complete guarded
map/transaction path, and lifecycle replay. Commit a source checkpoint before
timing. Review P/Q/I remote issue heads again after this implementation stage.

Only root commits/pushes. Worker files are owned separately; no main merge.
Toolchain `/home/agent/.cargo/bin`, Rust +1.100.0. The existing dependency cache is
at `/workspace/scratch/f24e11454917/toolchain/cargo` (set task CARGO_HOME only).
