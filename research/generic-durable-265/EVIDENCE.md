# Evidence index

| File | Content |
|---|---|
| VERDICT.md, gates.json | Merge decision, every breached formal bound, successful and failed product cells |
| accepted-absolute.csv, accepted-pairs.csv | Final source, five embedded cells, 12 matched rounds per cell, absolute measurements and raw pair ratios |
| final-absolute.csv | Initial decoder-only candidate. Its generic ELF was byte-identical to the final source's measured generic ELF |
| confirm-absolute.csv, raw.tgz | Unbounded-size second-wave experiment and all 60 matched rounds. It takes at most two waves |
| owner-absolute.csv, owner-pairs.csv, owner-gate.json | Fourth write policy. A contended singleton may absorb one waiting successor; no delay and no wait for the queue mutex |
| cross-final-absolute.csv, cross-final-pairs.csv | Same-file replay AB/BA controls. Timing units are ms. SHA-256 checked before and after |
| block-final-absolute.csv, block-final-pairs.csv | Offered SETEX P99 measured from request send and from scheduled arrival; P1 512 KiB verified reads after mixed traffic |
| product/absolute.csv | All nine engines with per-cell medians in physical units, success counts and result qualifications |
| product/rounds.csv, product/paired.csv | Absolute per-observation results and matched comparisons eligible for pairing by this driver |
| built-source.json, elf-receipt.json, *.sha, *environment.txt | Actual compiled source, driver lock, ELF and executable segment identities, runtime environment |
| raw.tgz | Original per-host receipts, both full product panels, all pilots, fault controls, CI receipts and failed first CI log |
| drivers.tgz, REPRO.md | Runnable controls and input source, including abandoned scheduling overlays |
| SHA256SUMS | Digests of every delivered file except the digest list itself |

The first and final full-product runs use names product-first and product inside the raw archive. Each includes its own gb1 and bfk archives. Confirm is a scheduler experiment. Final and accepted are the initial/final product-candidate runs, respectively. Owner is a further rejected-or-qualified-by-its-own-gates research control; its result never substitutes for product results. The stock generic driver reports P99.9 only with at least 100,000 timed samples. A blank is a missing or unqualified observation. RSS/PSS are whole-process samples. The drive that verifies 512 KiB reads performs 128 final reads after a 2,048-operation mixed phase; that control qualifies throughput, not P99.9.

The engine baseline is the merge of #116. Push and PR CI for the final head are in ci-final.json. CI kept its archive, directory sync, Write faults and protocol receipts. The explicit new ownership test fails on the production baseline and passes on the frozen code. The first CI's observed WouldBlock is explained by one demonstrated mechanism; the actual duplicating thread in that CI run was not observed.
