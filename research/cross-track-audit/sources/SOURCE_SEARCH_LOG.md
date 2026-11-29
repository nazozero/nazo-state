# Search, access and recovery log

Date: **2026-11-29 UTC**. The detailed URL/code observation ledger is
`SOURCE_PROVENANCE.json`. This file records the search workflow and its
limits, rather than copying copyrighted papers into the repository.

## Scope and provenance discipline

The original research notes were read from the frozen archives only.
Original source documents were obtained through web search/open and the
GitHub file connector. Formal code hashes are **Git blob identifiers**, not
proof that every file belongs to one pinned dependency closure. No Lean
build, Comparator, independent kernel, external proof solver or original
research benchmark was executed by this sub-audit.

A web search result can contain an abstract or first page. That is recorded
as an abstract/first-page read even if the result gives a PDF URL. Only the
specific original proof sections enumerated in the provenance file are
claimed as inspected. No nonexistent independent validation is inferred
from a formal endpoint or a committee's release of material.

## Exact final reproducibility queries

These exact strings were executed with `system1_search_query` on the audit
date. The first three used `recency:30`; the fourth had no recency filter.

1. `site.math.mit.edu/~drew/shortgrh "72fead10"`
2. `site:eccc.weizmann.ac.il/report/2026/347 "Mazor" "Pass"`
3. `site:kitp.ucsb.edu "4th-Statement-About-Quantum-YangMills-Theory_Nov-25"`
4. `"N-fold integer programming" "Proposition 4.1" "Theorem 4.2"`

The final search directly recovered Sutherland's verification page and the
original N-fold author PDF. The ECCC result included the first page of
TR26-347, giving its fixed request-pattern GIR abstract and Theorem 1.
That is not treated as a complete proof read. The KITP search did not add
new indexed text; its actual two-page statement had already been opened
and read directly.

Earlier searches covered these topics: Dilworth's original paper and
Charron-Bost's clock-dimension paper; Felsner's up-growing online chain
partition; alternating refinement/safety games; Diaconis–Sturmfels Markov
bases; N-fold Graver stabilization and sensitivity/proximity; nonadaptive
linear data structures, sparse factorization and locally updatable codes;
binary-energy/min-cut graph representations; RH/GRH verification; ETH/GIR;
CM-Hodge/BSD; fluids/Yang–Mills; and constructive equal-sum bundles.
Their exact individual query strings were not persisted before conversation
compaction and are **not reconstructed as purported exact commands** here.
The observed URLs, reading scopes, source references and discovered failures
are retained in the JSON ledger. Reopen those primary URLs for recovery.

## Exact local discovery/read commands used in the final pass

Working directory for relative paths:
`/workspace/scratch/b380895b962a/nazo-state`.

```sh
ls -l research/cross-track-audit/sources
tail -n 45 research/cross-track-audit/sources/MATHEMATICAL_SOURCE_AUDIT.md
tail -n 45 research/cross-track-audit/sources/MARKED_GRAVER_RECOURSE.md
sed -n '1,260p' research/cross-track-audit/sources/MATHEMATICAL_SOURCE_AUDIT.md
sed -n '1,220p' research/cross-track-audit/sources/DYNAMIC_REPRESENTATION_INTERFACES.md
sed -n '1,150p' research/cross-track-audit/sources/MARKED_GRAVER_RECOURSE.md
rg --files /workspace/scratch/b380895b962a/frozen/17/research/math-physics-round2/sources /workspace/scratch/b380895b962a/frozen/18/research/number-theory-algebra/sources /workspace/scratch/b380895b962a/frozen/16/research/round2-math-foundations/sources /workspace/scratch/b380895b962a/frozen/19/research/round2-complexity/sources
rg -n '^#|^##|^###' /workspace/scratch/b380895b962a/frozen/17/research/math-physics-round2/sources/FLUIDS.md /workspace/scratch/b380895b962a/frozen/17/research/math-physics-round2/sources/YANG_MILLS.md
```

An earlier final-pass command used lowercase `fluids.md`/`yang-mills.md`
and failed because filenames are case sensitive. `rg --files` immediately
resolved the actual uppercase filenames. A multi-file editorial patch
failed atomically when a paragraph belonging to the marked-Graver note was
accidentally addressed to the interface note; the corrected file-targeted
patch succeeded. Neither failure is evidence about a mathematical claim.

## Access failures and how they changed conclusions

| Attempt | Observed issue | Consequence |
|---|---|---|
| CMZ SODA 2026 full publisher PDF | Unavailable | Only abstract/metadata and Jin's use read; no exact theorem import as independently audited |
| Charron-Bost 1991 full text | Inaccessible | Original prior identified from publisher and author bibliography; no full proof audit claimed |
| Diaconis–Sturmfels original scan | Empty PDF text layer | In-memory raster/OCR of printed pp.374–376; imperfect OCR acknowledged |
| Guessed Hirsch formal path | 404 | Actual `Geometry/Hirsch/Main.lean` fetched; failed guessed path is not a missing theorem |
| Felsner publisher link | Wrong first identifier, then HTTP 403 | Correct original author PDF found from publication page |
| Yuchen Mao author searches | Unrelated ML and PDE namesakes | Correct Zhejiang TCS profile identified; no messages sent, no false authorship inference |
| Exact dynamic permutation probe threshold search | No matching paper located | Global originality remains unresolved, with classical ingredients explicitly credited |

For the scanned Markov-basis paper, the PDF was downloaded in memory and
hashed. `pdftotext` yielded no useful text. Python subprocess calls fed the
bytes to `pdftoppm -f p -l p -r 130 -`, then the raster output to
`tesseract stdin stdout`, for PDF pages 12–14. The exact PDF SHA-256 and
byte count are in the ledger. No entire source paper was saved to the
research branch.

## Reproducing the independent finite witnesses

These are small mathematical checks, not engine benchmarks. They require
only Python's standard library and do not import author checkers.

```sh
python research/cross-track-audit/sources/verify_online_chain_witness.py
python research/cross-track-audit/sources/verify_representation_interfaces.py
python research/cross-track-audit/sources/verify_marked_graver.py
```

Saved outputs are `online-chain-witness.json`,
`representation-interfaces.json`, and `marked-graver.json`.
The first checks both adaptive branches of a width-two online-chain witness;
the second checks safety-game deletion layers and the forbidden-placement
cycles for sizes 3 through 8; the third checks 807 old/request/target cases
for sizes 1 through 5, plus growing-identity and changed-box negative
controls. None infers an unbounded theorem from finite enumeration.

For the separate frozen #19 arithmetic checker review, use
`NUMERIC_CHECKER_REVIEW.md`. That work reads the independent checker and
the frozen producer/orchestrator/library; it does not execute the original
benchmark, import the author's checker, or turn timing ratios into an
engine-level claim.

## Review handoff

1. Read `MATHEMATICAL_SOURCE_AUDIT.md` for the scientific assessment.
2. Use `SOURCE_PROVENANCE.json` before citing any external status or theorem.
3. Review `MARKED_GRAVER_RECOURSE.md` against N-fold Lemma 3.2,
   Proposition 4.1 and Theorem 4.2. In particular retain unchanged boxes,
   fixed augmented matrices, one unit marker and exact-key limitations.
4. Use the safety-game, online-chain and graph-decoder notes as precise
   research interfaces. They are applications of established theories.
5. Continue only the explicitly ranked unresolved interfaces. No source
   headline is a substitute for a finite representation and cost reduction.

