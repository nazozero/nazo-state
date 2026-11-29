# Reproduce the accepted two-vacancy-transfer construction

Run from the repository root on this independent #26 branch. No SAT solver
is needed to accept the saved construction. `rank_two*.py` are discovery
records; do not rerun them merely to replay the certificate.

## Mathematical certificate

```sh
python3 research/exact-orbits/orbits/check_rank_two_vacancy.py \
  research/exact-orbits/orbits/rank-two-vacancy-candidate.json \
  --check-successors research/exact-orbits/orbits/rank-two-vacancy-successors.json \
  --out /tmp/issue26-rank-vacancy-replay.json
```

The checker uses Python's standard library. Expected primary counts:
79 normalized states, 273 concrete states, 163 logical keysets, 1,704
state/request pairs, relocation histogram `0:260,1:782,2:662`. All six
corrupted family/edge certificates must be rejected. The retained 46,067
byte successor certificate records every changing request, exact returned
value's source and ordered vacancy moves. Query, existing-key value
replacement, absent deletion and rejected full insertion retain the layout.

To reproduce the earlier, weaker endpoint-only discovery, if needed:

```sh
python3 research/exact-orbits/orbits/check_rank_two.py \
  research/exact-orbits/orbits/rank-two-candidate.json \
  --out /tmp/issue26-rank-endpoint-replay.json
```

Its 74-state family is valid at endpoint recourse two but can need three
native survivor transfers. It is retained as the path to the stronger
construction, not the final implementation's decoder.

## Safe Rust prototype

Use exactly Rust **1.100.0**, Edition **2024**. The verified compiler reports
commit `0ef1bc386059596dada8fb65b50425aab2ea637a`, dated `2026-11-09`, LLVM
`23.1.5`. Use this environment's own installation rather than copying a
path from another researcher's historical workspace. With rustup:

```sh
RANK_RUSTC="$(rustup which --toolchain 1.100.0 rustc)"
"$RANK_RUSTC" -Vv
"$RANK_RUSTC" --edition=2024 -D warnings -C opt-level=2 \
  research/exact-orbits/orbits/rank_blocks.rs -o /tmp/issue26-rank-blocks
/tmp/issue26-rank-blocks > /tmp/issue26-rank-blocks-replay.json
python3 research/exact-orbits/orbits/verify_rank_rust.py \
  research/exact-orbits/orbits/rank-two-vacancy-candidate.json \
  /tmp/issue26-rank-blocks --out /tmp/issue26-rank-native-replay.json
```

The included `rank_two_family.rs` is the accepted 79-row table with a source
certificate hash. `generate_family.py` deterministically regenerates it;
the generated table is not runtime mutable metadata.

The standalone test runs 80,000 deterministic requests for `B=1,2,4,16`,
after filling every physical slot. It compares 1,831,720 returned/surviving
native value entries against a separate `BTreeMap` oracle. The independent
Python driver checks 8,190 native requests over every concrete family state,
nonconsecutive labels, repeated homes, rank deletion shifts, exact miss
queries, replacements, absent deletes and full rejection. The payload type
does not implement `Clone` or `Copy`.

Accepted maxima are two changed survivor positions, two native survivor
transfers and zero extra survivor staging cells. Core block operations use
fixed-size stack arrays and no heap allocations. Global locating still
scans blocks. These runs establish correctness of a sequential prototype;
they are not performance measurements or a concurrency/durability proof.

## Manifest and evidence levels

`MANIFEST.json` binds the accepted source, compiler, generated table and
receipts by SHA-256. A different host can legitimately produce a different
binary hash; the source/compiler identity, mathematical counts, transcript
hash and observable behavior must be inspected rather than normalized away.
The exact proof is `RANK_TWO_THEOREM.md`.

The final cost review changed the generated table from a by-value `const`
array to a shared `static` array and made successor selection iterate by
reference. The 8,190-case native receipt was replayed against that exact
new binary and produced the same complete output transcript. The earlier
80,000-request product receipt is retained with its original source/binary
identity in `MANIFEST.json`'s `receipt_bindings`; it is not relabeled as a
run of the final binary.

`SEPARATOR_THEOREM.md` is a separate human-readable parameterized proof of
the charged-slack control. It has **not** received an independent finite
implementation/check in this subtask and is not included in the Rust
prototype's acceptance count. The completed rank construction became the
primary line once it strictly improved the zero-slack movement result.

Next step: independently review the rank-family and product proof, then
study an implicit searchable orbit that reduces global locating work while
preserving exact negative queries and bounded local recourse. This replay
guide does not invoke another solver run or a broad benchmark.
