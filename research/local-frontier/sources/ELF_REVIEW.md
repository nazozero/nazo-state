# Actual executable inspection before the round-six campaign

The measured executable is `prototype/target/release/bench-final`, SHA-256
`66f9b6ea96909a8e859904441d9beea75f978a6da4c4d9468482a3b8a2134608`.
The corresponding library source is
`f9bad4eee54bd74f2201d5ea180335f433ed3d5247ac3494f0936623c418be27`, and
benchmark source is
`a279895e34ed6dd3e25db91511f29731643cfea15f3c364b01b2e73528f3f2da`.
[The machine-readable receipt](ELF_REVIEW.json) records compiler, build options,
symbol extents and disassembly hashes. All four backends use this same binary.
This inspection was performed by the harness author; independent proof/code
review and later arithmetic review are separate evidence.

The build uses exact Rust 1.100.0 / LLVM 23.1.5, Edition 2024, release with thin
LTO, one codegen unit and debug information. No custom RUSTFLAGS, encoded
RUSTFLAGS, build target or target-directory override was present. This is the
actual benchmark executable, not a detached assembly probe.

| Retained operation | Actual executable evidence |
| --- | --- |
| Worker loop calls real operations | `bench::worker` at `0x268c0`; its unsampled paths call `Args::write` at `0x26c76` and `Args::read` at `0x26d80`; the sampled paths also call those actual functions |
| Local lookup admission | `Args::read`: `xchg` of LOOKUP at `0x28585`, followed by a distinct gate load and validation branch |
| Permission projection and clear | Native address store at `0x289ad`; final zero store at `0x28a3f`; these are ordinary stores, consistent with Release lowering on this x86 target |
| Actual Vec read and verification | Masked index at `0x289dd–0x289e1`, byte load at `0x289f2`, version/odd-fill comparison immediately afterward |
| Actual String access | Pointer load and first-byte load at `0x28a21–0x28a25`, comparison against `n` at `0x28a2f`; the String read was not folded away |
| Local writer admission | Read-before-CAS polling at `0x2afc0–0x2afe2` retains the local byte `lock cmpxchg` but waits on ordinary loads while closed; it addresses the selected shard, not one global Root |
| Admission observation reuse | Slot load at `0x2b023`, LOOKUP wait, then `test`/`setne`/`or` at `0x2b03c–0x2b042`; the cut boolean consumes that already-required load |
| Full native initialization | Nonzero buffer `malloc` and `memset`, plus separate String allocation and 20-byte initialization; `Args::write` has no `calloc` call |
| Paid stable native node | A 72-byte `malloc` at `0x2b7e0–0x2b7e5` and field transfers remain; all three local modes pay this extra native allocation |
| Exact death wait and real frees | Retired-address equality scans and yield paths remain; old Node and both owned allocations are freed in actual update/teardown paths |
| Native payload destructor | `drop_glue::<bench::Payload>` at `0x1da60` has both Vec and String frees; final backend destruction is explicitly before the lifecycle endpoint |

The local modes share a native-node allocation/layout to isolate permission
choices. They are **not** the minimum possible layout for a blocking lock:
the production baseline stores its value inline in each table record and
avoids the extra Node allocation/dependency. That is why the actual Baseline
is a required strong control. No advantage of retaining a projected borrow
should be called a free improvement to the ordinary callback contract.

Static symbol mentions are not executed allocation or instruction counts.
`Args::read` also contains the two-key transaction path, so its disassembly
includes transaction staging/control branches and allocations; this does not
mean every point read allocates. No cycles, cache misses or coherence traffic
were measured by this inspection.

The earlier development smoke intentionally remains tied to its original
constructor and callback. The change to nonzero fill removes the zero-byte
`calloc` path; the change to masked sampling/String first byte removes unrelated
benchmark divisions. Neither is credited as a publication-algorithm speedup.

To reproduce the local disassembly inspection, build the frozen source with
the command in the receipt, run `nm -S -C --defined-only` on the resulting
binary, and use each symbol's start and start-plus-size as `objdump -C -d`
address bounds. Compare actual binary/source digests before using recorded
addresses, because another build environment can change addresses and bytes.
