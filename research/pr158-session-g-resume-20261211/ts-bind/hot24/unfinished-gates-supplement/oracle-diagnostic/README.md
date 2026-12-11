# First standalone-oracle diagnosis

This is a bounded diagnosis after the first supplemental audit failed. It is not another audit or an accepted reader change. The frozen first report and its 253 functional errors remain unchanged.

The predeclared read plan selected exactly three original members: the standalone `verify-samples-helper` capture receipt (6,236 bytes), request sequence (1,280 bytes), and response sequence (564,846 bytes), for a total of **572,362 bytes**. All three were read once in this diagnostic, compared with the identities from the first supplement ledger, and reached original ZIP EOF/CRC with matching SHA/size. No original inventory, compiler, ELF, metric, or other observation body was reopened. The raw three members are retained locally and remain independently recoverable from the original artifact; they are not duplicated in the small Git diagnostic handoff.

The first actual request is `TS.RANGE g:regular:0 - +`. Its first response has 1,024 sample rows. The first sample is timestamp `:1700000000000` and value `+1.25`: the numeric payload is a RESP simple string containing four bytes, `1.25`. The f64 little-endian bytes are `000000000000f43f`, exactly equal to the frozen fixture's first value.

The unchanged structural decoder already recognizes `+` and returns a bytes payload. The later `sample_range` numeric-marker check at `hot_resp_v1.py:150` accepts only `$`, `=`, `,`, and `:`. It therefore raises `sample numeric reply` before `float()`, finiteness, or exact-bit checks. The unchanged call path is `Functional.oracle_control` → `snapshot` → `sample_range`. This proves the precise reason for the first rejection, but does not validate the remaining standalone oracle or the dependent 252 TS observations.

An independently reviewed representation adapter may be considered only after confirming the exact product serializer. All timestamp, row-count, bytes-type, float, finite, exact-f64 and original capture-boundary gates must remain. This diagnosis does not implement such a change and does not authorize rerunning any closed source/ELF/commands/KV/metric layer. Parent controls the next prospective step.
