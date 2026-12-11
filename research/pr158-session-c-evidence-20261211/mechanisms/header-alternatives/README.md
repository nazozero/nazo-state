# RESP bounded-header loop alternative

## Recommendation

Change only the iterator extent in the bounded-u64 candidate:

```diff
-    for (i, &b) in after.iter().take(18).enumerate() {
+    for (i, &b) in after[..after.len().min(18)].iter().enumerate() {
```

Keep `after.get(i + 1)` on the full `after` slice. The delta is in `bounded_slice.patch`; `resp_bounded_slice.rs` is the complete scratch source snapshot. The agent did not modify the C worktree in this follow-up.

## Semantic argument

Both iterators yield exactly the byte/index sequence `0..min(after.len(), 18)`. The bounded slice is always in range. A CR at index 17 still inspects LF at index 18 using the original `after`; truncating that lookahead would break accepted 17-digit headers. Nondecimal bytes still set `valid = false` and defer diagnostics until a complete terminator. Missing LF, bad LF, empty headers, 18-digit rejection, the nonzero cursor, and stopping before the next frame retain their behavior.

Each digit is capped at nine. After `i` accumulation steps, `n <= 10^i - 1`; `i <= 18` ensures ordinary u64 arithmetic cannot overflow. A valid complete header has at most 17 digits. No wrapping arithmetic, unchecked access, unsafe block, command specialization, or target-specific instruction requirement was introduced. The end-of-header `usize::try_from` remains.

## Small source-level equivalence

`equivalence/test.log` records six passing tests in 0.65 seconds, with debug assertions and overflow checks enabled. Coverage reuses the existing oracle: 13,122,560 byte-edit/all-prefix differential observations, 100,000 randomized mixed-numeric/binary headers across their prefixes, and two shared boundary tests on both implementations. The frozen parent source, scratch candidate hashes, compiler and command are in `equivalence/evidence.json`. This checks header semantics; it is not a service or performance result.

## Standalone code generation

All three exported functions use rustc 1.100.0, edition 2024 and `-O`. Symbol bytes come from rustc `--emit=obj` and `nm -S`. Mnemonics are counted between `header:` and `.Lfunc_end0`, excluding labels/directives. Alignment contributes to symbol bytes, but not mnemonic counts.

| Variant | `header` symbol bytes | Instructions excluding `retq` | Including `retq` |
|---|---:|---:|---:|
| Parent: checked usize + take | 340 | 84 | 87 |
| Original candidate: bounded u64 + take | 1520 | 354 | 360 |
| Alternative: bounded u64 + slice | 313 | 77 | 83 |

The bounded-slice form compiles to one loop in this compiler. Its `min` extent is calculated once and there is no added slice bounds-panic path. The digit recurrence uses LEA arithmetic. The parent contains both `jo` after `mulq` and `jb` after `addq`; counting only `jo` understates removed overflow branches. Complete counts, object commands, source hashes and assembly hashes are in `evidence.json`.

## Short headers and evidence limits

The expanded candidate does not execute every expanded block for a short header: CR exits early. Static expansion alone cannot establish a speed regression. The bounded-slice form introduces an upfront `min` calculation and keeps a loop backedge; the tradeoff for one- or two-digit headers can differ from long headers. The compact loop removes digit-overflow paths and uses fewer saved registers in this standalone export, but neither static counts nor symbol sizes establish service CPU cycles.

The production header is inlined and influenced by callers/LTO. The source form changes optimization opportunities; it does not guarantee that every compiler or callsite retains the loop. Recommend this minimal next full-build candidate, then use the planned full-feature TCP A/B and correctness suite. No Cargo build, service run, throughput benchmark, or production-binary comparison was performed in this follow-up.
