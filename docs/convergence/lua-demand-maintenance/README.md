# Session D: demand driver Clippy maintenance

This branch preserves the first ordinary CI failure from tool source
`7e98d1d499cf23cafb4a4dce5ac444403b744f27`. Run `48839008508`, correctness job
`150173508556`, rejected one `clippy::chunks_exact_to_as_chunks` diagnostic under
`-D warnings` at `lua_path_bench/demand.rs:133`.

The affected function is `property(fields, name)`, which reads key/value pairs
from FUNCTION LIST metadata. The initial collaborator message called it a hex
decoder; reading the actual source corrected that description before this
change. The complete decoded original job log, including ANSI and timestamps,
is retained unchanged beside this note. Its byte count and SHA256 are recorded
in `receipt.json`.

The only Rust change uses `as_chunks::<2>().0.iter()` for the same pair sequence.
The existing odd-field-count rejection still occurs first. Field order,
missing/duplicate checks and reply validation are unchanged. No lint suppression,
product-source change or measurement-protocol change is introduced.

The original dedicated study run `48839008374` continues on its original frozen
source and driver. This maintenance branch does not match the dedicated
workflow's automatic branch trigger. Its results cannot replace the original
study's source identity, and this change does not authorize a performance rerun.

Local validation is limited to Rustfmt parsing/format checking and a native Git
readback proving the one iterator replacement is the complete Rust delta. No
local Rust compilation, product execution or performance test was performed.
The maintenance branch's ordinary isolated CI must validate the actual fix.
