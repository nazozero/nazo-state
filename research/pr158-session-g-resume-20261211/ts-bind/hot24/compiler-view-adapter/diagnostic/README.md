# Original compiler-view diagnosis and minimal reader candidate

This is an explicitly authorized, bounded supplement to the preserved first
audit failure. It is not another product run, performance experiment, complete
artifact audit or acceptance decision. The first report `83057878…`, exit 1,
all original numerical adverse observations and unknown functional gates remain
unchanged.

## Exact original reads

The first audit serialized inventory success but did not persist its member map
or small JSON byte cache. Consequently the necessary original index was read
once in this diagnostic and retained for subsequent work. The read plan was
written before each phase. One `ZipFile` instance read exactly three members:

| Member | Bytes | SHA-256 |
| --- | ---: | --- |
| `inventory.json` | 23,366,843 | `ce951625d0b2037b992caeb604b1816c4b69e640d305946a557e8e6164ce3b04` |
| `builds/baseline/manifest.json` | 207,981 | `4e232c6cb0a237f1259ce58cbdaade9d8a06d906650eac18f98985f0b7af0244` |
| Baseline core rustc receipt ending `82e68486f2bfac3b39d88cd2c73e7b3c309cbfa443e63c0b2248ecaa3f5ce8f7.json` | 16,121 | `82e68486f2bfac3b39d88cd2c73e7b3c309cbfa443e63c0b2248ecaa3f5ce8f7` |

Total decoded bytes were **23,590,945**, below the declared 64 MiB ceiling.
All three reached EOF and passed ZIP CRC. The latter two also matched their
original inventory size and SHA-256. The original compressed archive identity
and complete inventory-membership proof are inherited from the first audit;
they were not recomputed. Parsing the inventory index did not open any of its
other referenced members. No ELF body or measurement data was read.

The complete index and manifest remain external at the paths in
`diagnostic-receipt.json`; they need not be published again. The selected
producer core view includes its exact JSON pointer and manifest identity.

## Confirmed difference

The original baseline/core raw argv contains exactly one bare codegen option:
`linker-plugin-lto`. The independently parsed full effective value is `yes`.
The original producer's derived `effective_codegen` map omits it because its
frozen code records only options containing `=`. Its complete raw codegen
options, cfg values and exact feature set agree with the original argv.

The source reader incorrectly compared the producer's abbreviated derived map
to the complete effective map. `compiler-view-difference.json` preserves this
actual counterexample and the original member identities.

## Candidate and unchanged constraints

`hot_source_view_v2.py`, SHA-256
`8dccb7fe63500228c22776dc3176e491a1eb8922e1f692f00959f66c1375ab3a`,
is a separate candidate; the published `hot_source_v1.py` remains unchanged.
Its sole logic change independently reconstructs the producer's exact
equals-only map from the same original raw options for the final derived-view
comparison. It still compares every recorded raw option exactly.

All earlier gates continue to use the complete real last-effective map, including
bare Boolean options: O3, thin linked LTO, CGU 1, debug 1 and disabled debug
assertions. Exact full features, cfg, source paths, manifests, actual compiler
and Cargo output, ELF, process-group and CPU binding checks are unchanged.
No producer field is edited or ignored. No threshold, roster, production source
or numerical result changes.

The candidate retains the existing `Sources(evidence, objects, identity)` API.
Supplementary auditing, if authorized after independent review, must inherit
the first closed inventory/numerical evidence and run only unfinished gates.
It must retain this diagnostic and the original first failure separately.
