# Final publication-integrity audit

The hardware/prototype agent performed a read-only audit of Git blobs,
working files, recorded source digests and the three existing measurement
executables. No build, correctness test, benchmark, old campaign replay or
scientific-result recomputation was performed. Only the new integrity JSON
and this review were written. Existing source and evidence were untouched.

Machine receipt: `evidence/final-integrity.json`, SHA-256
`dc9f3f2195705cd91a22f60a7c9dacd9a3f92fcf30b1bb05dcd2673026af2bee`.
Its result is **passed**, with no mismatched protected blob or source digest.
The receipt is 25,149 bytes and contains no binary or raw latency vector.

## Fixed comparators and protected scopes

| Checkpoint | Exact comparator |
| --- | --- |
| Parent C19 | `6a6953abc6a8b16599e3af9fb6bd069d6e64a429` |
| R3 scalar publication | `3fd25503cb614ec2ed64e7c20859d7594a2da523` |
| R5 dynamic source/matrix plan | `363dd73e38848be8373c98908c185c9d29ca15b2` |
| R6 dynamic evidence | `8c8e82602343a02e9b6d5ceab9ade109456461af` |
| R7 boundary source | `cdefaf1f82780aa6892b69ba09dd98c8b94c2ef9` |
| R8 boundary gate/codegen/matrix plan | `b3e9a72532474f62e3a9113552843ffa9e16531a` |

| Protected list | Comparator | Blobs checked | Result |
| --- | --- | ---: | --- |
| Every tracked blob inherited from C19 | C19 | 184 | Unchanged |
| Scalar prototype and verification crate files, including fixed crate documentation | R3 | 13 | Unchanged |
| Original scalar runners and summarizer | R3 | 3 | Unchanged |
| Original scalar gate/failure/matrix/provenance/summary evidence | R3 | 5 | Unchanged |
| Dynamic `.rs`, `.toml`, `.lock` files | R5 | 5 | Unchanged |
| Dynamic gate and matrix runners | R5 | 2 | Unchanged |
| Dynamic evidence, including retained compile failure | R6 | 5 | Unchanged |
| Boundary `.rs`, `.toml`, `.lock` files | R7 | 5 | Unchanged |
| Boundary gate runner | R7 | 1 | Unchanged |
| Boundary matrix runner | R8 | 1 | Unchanged |
| Published successful boundary gate receipt | R8 | 1 | Unchanged |

The historical parent and 41 further protected research files are disjoint:
**225 unique protected blobs** matched. Their content and Git file modes
were compared to the exact fixed commits. The JSON records all 41 research
paths with individual Git-blob/SHA-256 identities and a canonical manifest
digest for every scope. The 184 parent paths are defined unambiguously by
the complete C19 tree; its matched manifest digest is recorded in the JSON
without duplicating a long parent-file listing.

The method uses `git ls-tree -r -z COMMIT` and `git cat-file blob OBJECT`
to enumerate and read fixed bytes. Current bytes are independently hashed
with SHA-256 and Git's blob header/content hash; symbolic-link content and
executable file mode are handled explicitly. Manifest hashes use sorted
path records, canonical compact JSON with sorted keys, UTF-8 and no final
newline. Existing gate/matrix source manifests are also revalidated directly.

## Existing binaries agree with their execution receipts

| Executable | Current SHA-256 | Comparison |
| --- | --- | --- |
| `prototype/target/release/nazo-state-issue24-actions` | `dabc2b3e578821021893bc1a81efa1a23d7a20df25dc52eb8d88c415caa3d55e` | Gate and matrix before/after digests all equal |
| `dynamic/target/release/nazo-state-issue24-dynamic` | `efd003f0f3ab7ff550190e04906436e5ecf608883000be1425b5b39dfd393805` | Gate and matrix before/after digests all equal |
| `boundary/target/release/nazo-state-issue24-boundary` | `9c3badceb8ddff56ae7ca52eaddc378cc66a48f0e77ae7daefeb351d6ba0bcdc` | Gate and matrix before/after digests all equal |

All three files have actual ELF magic. This audit hashes them in place;
it does not copy them into version control or execute them. The separate
codegen receipts supply actual instruction/call-site inspection.

The current source hashes listed by both the gate and matrix receipts all
match: scalar manifests contain 12/14 entries, dynamic 6/7, boundary 11/12.
These counts overlap across receipts and are not additional unique files.
The recorded successful gates, complete matrix statuses and unchanged-source/
binary flags are consistent with the independent current hashes.

## Evidence identity and publication scope

Current JSONL byte digests match each matrix provenance:

- Scalar: `960368a7d2f8d6b689ec2af29c8928c89dccde6eba4f9c7e361d56cc60c97371`.
- Dynamic: `ce96534ddd45608ffea170a315be0a5f7e1504a04bc76f823a130a0f93b430c1`.
- Boundary: `8f265b36a4d5eaef5b6c45a545f99555ba6bb62dd3b14ea3218f1704c96ccb57`.

The nonempty row counts are respectively 236, 104 and 141, equal to their
recorded completed-row counts. This is an identity/count check, not a new
numerical analysis or execution. Dynamic and boundary summary digests match
their provenance. Scalar provenance has no summary-digest field, so its
summary is instead protected by the exact R3 blob comparison. All actual
summary digests are retained in the integrity JSON.

At audit time, `git diff --name-only C19` contained 77 tracked additions,
and there were three nonignored untracked matrix artifacts. Every such
path was under `research/issue24-round5/`. No tracked or nonignored
untracked change was outside that directory. Together with the inherited
184-blob check, this establishes no production change in the inspected
publication state. Ignored build products are excluded from that Git path
guard; the three relevant ELF files are checked separately above.

Current narrative, theory and review documents may still be updated by the
root outside the explicitly protected lists. The JSON records the audited
HEAD and timestamp rather than asserting a future immutable final commit.
The two new integrity artifacts are intentionally excluded from their own
hashes, avoiding a self-referential manifest. A later final publication must
preserve the protected lists if it is to retain this receipt's conclusion.

No new theorem, speedup, counter result, concurrency property or deployment
claim follows from this integrity audit. It verifies that the publication
continues to refer to the source, evidence and executable bytes actually
frozen and measured in the three separate campaigns.
