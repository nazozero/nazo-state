# Additional native manifest binding

The previously unavailable parent manifest was read successfully by one
explicit native Git operation on 2026-12-11 at 16:14:32 UTC:
`90e8903944216a7baa6a19cdaa44ac0c41026c92:docs/convergence/source-manifest.json`.
The metadata is 432040 bytes, SHA-256
`d7bbc7717b1a5244b285eafdc834d653a49b92c95a34238d04689a7eea45923a`,
and contains 2497 frozen file entries. The exact operation and output digest
are retained in `native-manifest-binding-read.json`.

All subsequent audit Git operations retain `GIT_NO_LAZY_FETCH=1`. No other
missing object or network retry occurred. No source/worktree/archive recovery
or product execution was performed.

## New checks

All four original archives pass additional `--native-manifests` audits:

| Original study | Profiles | Bound receipts per arm | Frozen manifest entries per arm |
|---|---|---:|---:|
| 90e89039 → c1d5c02e | debug and optimized | 686 | 2497 |
| d62dd44c → 04696970 | debug and optimized | 686 | 2497 |

The eight arm checks compare each committed manifest's exact size/SHA and
entry count with its original runner receipt, then require every archived
source-input size/SHA to equal that committed manifest's entry. Identical
source commits also have identical manifest identities across profiles.

The enhanced outputs have distinct `-native-manifests-audit.json` names.
`native-manifest-enhanced-commands.json` contains their exact replay commands
and retained stdout/stderr files. `native-manifest-binding-summary.json`
deduplicates the four immutable source identities and manifest digests.
The original failed probes and basic audit files are unchanged.

## Remaining boundaries

This closes the committed-manifest binding gap. It does not independently
fetch and rehash all 686 raw source files; full 2497-file verification remains
the original runner's recorded check. Executable bytes remain outside the
original archives and their hashes remain runner receipts. The separate TCP
inventory still lacks seven zero-byte native lock files, so its completeness
flag remains false. No A-adapted source or performance result is newly accepted.

## Committed evidence location

This directory contains only the additional binding receipts, the single
committed parent manifest metadata snapshot, four enhanced audit outputs and
their command stdout/stderr. The existing auditor and basic/probe results are
retained in the sibling `promotion-admission/` and `promotion-deadline/`
directories. No original artifact ZIP or existing result was changed or copied
into this addendum.

`native-manifest-enhanced-commands.json` preserves the exact original execution
paths as receipts. For replay in another checkout, resolve the auditor from
`../promotion-admission/audit_promotion_archive.py`, use the corresponding
frozen artifact metadata in the sibling directories, and supply the original
ZIP and native Git checkout paths. Retain `--native-manifests`.

The eight arm comparisons bind 686 archived input hashes each to their four
original committed manifests. They do not constitute an independent retrieval
and rehash of all source files. Paired ZIP inventory checks retain their prior
accepted scope; TCP still records seven omitted empty native lock files and
executable hashes still rely on the runner receipts.
