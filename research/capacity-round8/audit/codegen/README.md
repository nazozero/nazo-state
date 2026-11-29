# Native ELF evidence

`NATIVE_EVIDENCE.json` is generated from the ELF identified by its SHA-256. It contains eight real sweep symbols, all 32 timed sweep call sites and their DWARF inline stacks, and eight strict F7/Q8 native read/set comparisons. The differing panic source locations are decoded from ELF load segments and relative relocations, not inferred from symbol names.

This extractor was written by the sweep candidate's author. It supplements, and does not replace, the independent review and complete-path experiments.

From the repository root, reproduce against an immutable copy of the supplied normal ELF:

```bash
python3 research/capacity-round8/audit/codegen/review_native_elf.py \
  /tmp/q8-elf-review/ceff10c87b64/normal.elf \
  research/capacity-round8/audit/codegen/NATIVE_EVIDENCE.json
```

The script only reads the ELF with Python/binutils; it does not execute the binary. For another build, change the input path and re-review every changed fact before updating [ELF_REVIEW.md](../ELF_REVIEW.md). Do not transfer absolute addresses or a runtime conclusion between different binary hashes.

The final normal ELF SHA-256 is `ceff10c87b6421b7b7e8558bdf0961302b60c74ee22d6e9965681d355faec043`. `PREFREEZE_64826716a81c.json` preserves the earlier review's original SHA, status and addresses; it is historical evidence, not evidence for the final binary. `FINAL_NATIVE_EXCERPTS.asm` contains the decisive final retirement/copy excerpts, the complete Q8 Inline sweep and the Boxed/Owned normal-return unlock/release paths.

The human report includes the decisive old Inline copy/retirement excerpt and the normal-return unlock/owner-release anchors. Full disassembly can be regenerated with `objdump -d -C --no-show-raw-insn --start-address=ADDRESS --stop-address=END ELF`, where `ADDRESS` and `END = ADDRESS + bytes` come from this JSON. Keep large ELF/disassembly files outside Git.
