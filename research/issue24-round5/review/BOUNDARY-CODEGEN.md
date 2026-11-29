# Fixed-tree executable: actual timed-path inspection

The hardware/prototype agent inspected the existing R7 release ELF using
`file`, `sha256sum`, `nm` and `objdump`. **No source edit, rebuild, test,
benchmark or historical campaign replay was performed.** This is a codegen
receipt for the actual executable; separate agents reviewed the authored
source and proof.

## Identity and reproducible inspection

- Published source: R7 `cdefaf1f82780aa6892b69ba09dd98c8b94c2ef9`.
- Executable: `boundary/target/release/nazo-state-issue24-boundary`.
- SHA-256 before and after inspection:
  `9c3badceb8ddff56ae7ca52eaddc378cc66a48f0e77ae7daefeb351d6ba0bcdc`.
- `file`: ELF 64-bit LSB PIE, x86-64, dynamically linked, debug information
  present, not stripped; BuildID
  `b6c1bccc901e7337815e10468280951304ed4a22`.

Commands, substituting the above executable for `BIN`:

```sh
file BIN
sha256sum BIN
nm -n -C BIN
objdump -R BIN
objdump -d -C --no-show-raw-insn --start-address=0x19b00 --stop-address=0x1ad20 BIN
objdump -d -C --no-show-raw-insn --start-address=0x1e460 --stop-address=0x26de0 BIN
objdump -d -C --no-show-raw-insn --start-address=0x27410 --stop-address=0x27ec2 BIN
objdump -d -C --no-show-raw-insn --start-address=0x282a0 --stop-address=0x28730 BIN
objdump -d -C --no-show-raw-insn --start-address=0x29100 --stop-address=0x29400 BIN
objdump -d -C --no-show-raw-insn --start-address=0x29ff0 --stop-address=0x2a040 BIN
sha256sum BIN
```

All following addresses are linked ELF offsets before the runtime PIE
base. Main is `0x1e460`. The `Operation::apply` bodies are eager
`0x19b00`, reference `0x1a130`, and tree `0x1a520`. GOT `0x6c6e0`
resolves to `Instant::now` at `0x3e6a0`; `0x6c6e8` resolves to
`Instant::elapsed` at `0x3e6b0`.

## Connection to real measurements

| Throughput path | Timer start | Operation call | Loop back edge | Timer end |
| --- | --- | --- | --- | --- |
| Eager | `0x20df9` | `0x20ede -> 0x19b00` | `0x20f09 -> 0x20e60` | `0x20f1e` |
| Reference | `0x22a64` | `0x22b4e -> 0x1a130` | `0x22b79 -> 0x22ad0` | `0x22b8e` |
| Tree | `0x24c06` | `0x24cf1 -> 0x1a520` | `0x24d24 -> 0x24c70` | `0x24d32` |

Each loop loads a 64-byte request from the trace, passes the mutable state
address to its operation body, and mixes the returned value into a checksum
before continuing. Post-timer checksum comparisons remain at `0x20f3d`,
`0x22bad` and `0x24d51`. Expected-state replay and warmup have separate
call sites; the table identifies the actual throughput interval.

| Per-operation latency path | Timer start | Operation call | Timer end |
| --- | --- | --- | --- |
| Eager | `0x214d1` | `0x21542 -> 0x19b00` | `0x21552` |
| Reference | `0x23131` | `0x231a2 -> 0x1a130` | `0x231b2` |
| Tree | `0x2545b` | `0x254cf -> 0x1a520` | `0x254e1` |

Thus the inspected bodies are not unused wrappers, and both measurement
modes retain the native work described below.

## Three distinct maintenance paths

**Tree feedback.** The operation calls its real column evaluator at
`0x1a5cc -> 0x27860`, computes mask/bias, and changes the cached row tag
with a memory XOR at `0x1a5eb`. Its ancestor loop performs another memory
XOR at `0x1a600`, tests for the root, decrements the node and shifts right
at `0x1a60d`/`0x1a610`, then branches back at `0x1a616`. All ancestor
writes remain; they were not replaced by a scalar-only image update.

The tree column evaluator traverses the current BTreeSet of derivatives.
Node/child memory loads remain, including `0x27900`; it loads the selected
subtree sum with `xor (%rdx,%rdi,8),%rax` at `0x27a24` and continues at
`0x27a31 -> 0x278c0`. The returned post-operation column query calls this
same evaluator at `0x1aa7a`. Current support therefore causes actual timed
traversal and sum reads, including in irregular and pure-point workloads.

**Eager feedback.** It reads the actual source-column sum at `0x19bc4`
and updates the row tag at `0x19bd2`. For nonzero delta and nonempty actual
odd-column membership, it walks that row's BTreeSet, updates each selected
column summary with a memory XOR at `0x19d85`, and loops at
`0x19d94 -> 0x19c20`. Empty-set and zero-delta exits remain. This peer
does not scan raw payloads or absent columns.

**Fixed-reference feedback.** It reconstructs the source through
`0x1a1d9 -> 0x282a0` and changes its tag and scalar total image at
`0x1a1f5`/`0x1a1f9`. Its column evaluator combines residual sum and image
at `0x282e3`–`0x282eb`, traverses the actual exception set, and reads a
selected tag at `0x28481`, continuing at `0x28494 -> 0x28310`.
The post-operation column call is `0x1a442`. A dense current exception
set still causes real work in this executable; the reference method was
not silently converted into the tree method.

## Exact native keys, point writes and ownership remain

The tree getter at `0x27640` retains hash arithmetic, control-byte memory
load `0x277ad`, full 64-bit key equality `0x277d7`, and probe back edge
`0x27809 -> 0x277aa`. Its successful result reads the actual tag and
record residual at `0x27831`/`0x27835`. The operation calls this getter
at `0x1aa1e` and dereferences the returned Box payload ID at `0x1aa30`.
The peer getter at `0x1ab40` likewise retains control-byte load `0x1acab`
and exact-key comparison `0x1acd5`, and is called at `0x19f98` and
`0x1a3d5`. Their payload-ID dereferences are `0x19fc5` and `0x1a402`.

Point mutation calls a real mutable HashMap lookup (`0x1a55d` for tree,
`0x19b40`/`0x1a170` for peers). Selected summary and residual stores
remain at `0x1a5a0`/`0x1a5a4`, `0x19b83`/`0x19b87`, and
`0x1a1b3`/`0x1a1b7`. The compiled tree also contains an inlined native
removal probe with full-key comparison at `0x1a7b3` and bucket-control
stores at `0x1a995`/`0x1a998`; it does not substitute integer slot IDs.

Tree insertion at `0x27ab0` retains hash/key probing, an allocator call
at `0x27cec`, payload initialization at `0x27cfb`, and key/Box-pointer/
row/column/residual stores at `0x27d62`–`0x27d76`. The residual-column
repair is `0x27db1` and incidence repair call `0x27dd5`. The table's
operation body reaches this insertion via `0x1a90a`. Allocation therefore
occurs inside a measured insert. Eager and reference insertion retain their
allocator calls at `0x274a3` and `0x285a0`, followed by payload stores
and native record insertion.

Tree removal repairs its residual summary (`0x1a9c6`), calls incidence
repair (`0x1a9e7`), reads the removed payload ID (`0x1a9ed`), then calls
deallocation (`0x1aa07`). Eager and reference removal deallocate at
`0x19e3d` and `0x1a284`. GOT `0x6c620` and `0x6c628` resolve to
`__rust_alloc` and `__rust_dealloc`, at `0x287d8` and `0x287e0`.
This confirms allocation/free calls, not an allocator-call census.

Tree relabel preserves its real mutable lookup and two old/new membership
repair calls (`0x1a89d`, `0x1a8cc`), followed by row/column/residual
stores (`0x1a8d2`–`0x1a8da`). GOT `0x6c660` resolves those incidence
calls to `0x29ff0`. That function toggles the node at `0x2a001`, computes
the two child addresses, conditionally toggles the first at `0x2a01e`,
and conditionally tail-calls the second at `0x2a033`. Leaf bounds remain.
The toggle body at `0x29100` retains tree searches, key comparisons
(`0x29170`), removals, node/cardinality stores and allocation/deallocation
paths (`0x292e5`, `0x29373`). Native membership repair is real measured
container work, not merely a source-level count of up to three XORs.

## Limits of the receipt

The inspected optimized executable retains the intended semantic work and
different maintenance patterns for all three candidates. It also retains
hashing, bounds checks, tree pointer traversal, allocation, checksum work
and request copies. Inlining differs across monomorphizations; source
operation counts must not be presented as measured instruction counts.
No conclusion attributes future timing solely to the algebra.

This is not a performance result, PMU reading, dynamic allocation census,
cache/coherence measurement or proof of physical CPU isolation. Ordinary
memory XOR is not atomic; alignment no-ops are not coherence traffic.
Actual elapsed times and adverse cases belong to the separately frozen
141-row matrix, with its complete provenance and native-state comparisons.
