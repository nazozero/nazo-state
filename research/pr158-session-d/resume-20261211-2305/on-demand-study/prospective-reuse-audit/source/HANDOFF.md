# Prospective exact-ELF reuse source reader

Frozen before reading any real result of study run `48854468538` / head `2738c1de0b52c206a9b7ccc928464f9f62fbaa47`. This delivery is a source reader plus synthetic controls, not a result or acceptance of the study.

## Invocation and dependencies

```
python3 demand_reuse_source.py --evidence DOWNLOAD/unpacked/demand-reuse-evidence --repository NATIVE_GIT --output NEW_OUTPUT_DIRECTORY --provenance DOWNLOAD/provenance.json
```

Only Python standard library and the unchanged independent modules `demand_source.py` (`a166…`) and `demand_compiled_gate.py` (`c13…`) are imported. No producer validator, analyzer or runner is imported. The only subprocesses are fixed native Git reads. Native Git must contain `2738c1de…`, `7e98d1d…`, `f7ca6758…`, and `c75287c8…`. Output must be a new directory outside the evidence.

The paired downloader supplies the frozen source-case bytes, raw API metadata, full ZIP hash and complete regular-member index. Bounds are 12 GiB expanded, 100,000 members and 1 GiB free after extraction. This reader independently hashes every actual extracted regular file against that complete index; it does not claim a second read of the compressed ZIP. All four actual new ELF bodies are hashed and checked for ELF magic. The original ten rlib bodies are intentionally absent here: their byte proof is inherited through the actual same-job c13 gate, fixed original ZIP, raw old inventory, pinned original manifest and bound compiled sidecar. The original public-test ELF bodies remain absent; the four raw named-pass/list streams are reparsed.

Current Python/protocol inputs are matched to native `2738…`; the seven Rust source inputs are matched to native original `7e98…`. Original compile/features/profile identities must be unchanged except for the four relocated executable paths. New recorded commands bind the actual gate invocation, download, smoke, AA and AB to their raw outputs. Old host monotonic values are only checked in the old domain. New driver/server/reopen command paths, arguments, actual reports, EOF/exit and acknowledged-state recovery belong to the new domain. Both AA identities must use the same parent server and driver.

Only top-level `demand-smoke`, `demand-aa` and `demand-ab` are traversed for new execution. Smoke covers 108 actual command contracts but never supplies a performance sample. All original `origin/demand-aa` data stays provenance. Numeric histograms, sample floors, counters and AA/order decisions require the separate independent metrics reader.

## Receipt and joint gate

`receipt.json` has schema `pr158.independent-demand-reuse-source-audit.v1`, status `verified`, `partial` or `failed`, positive `checks`, `findings`, `manifest_sha256`, `protocol_raw_sha256`, `protocol_canonical_sha256`, `study_head`, `run_id`, and `observed_outcome`.

Verified complete study outcomes are exactly `complete-AA-AB` or `AA-quality-inconclusive`. The latter requires full fresh AA, saved AA gate rejection and no AB. Partial prefixes return nonzero, retain original available command references and unavailable scopes, and never become complete AA rejection. A separate metrics reader must independently agree; source verification alone makes no adoption claim.

Sidecars are compact source bindings, inherited origin bindings and a streaming actual-command identity table. Full raw data stays in the original artifact. Original ten rlibs are explicitly counted as inherited, zero rehashed by this post-run reader; original public ELF absence is explicit.

## Prospective controls

Final control invocation ran **56 synthetic tests**, exit 0, in 0.409 seconds; four input source hashes stayed unchanged. Controls cover safe exact member bindings and source-case freeze, missing byte-proof flags, old failure/zero-accepted boundaries, c13 identity, unchanged compile profile/argv, actual driver/server paths and streams, same-host clocks, normal close/reopen, both AA ELF roles, all 108 smoke contracts with 36 Embedded and 36 TCP durable reopens, extra raw cells, AA failure without AB, and early AB rejection. No actual product, compiler, server, new study result or large archive was accessed.

`controls-final/receipt.json` and original stdout/stderr retain exact invocation and hashes. `native-input-preflight.json` only verifies native Git trees, c13/a166 bytes and the seven original Rust blobs.

The first 41-test run retained one fixture failure in `controls-initial.stderr`: expected and mutated argv shared one Python list, so the test modified both sides. The fixture was corrected by copying that list. No reader rule was relaxed for this failure. The subsequent 52-test refinement and final 56-test run remain saved.
