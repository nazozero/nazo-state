# P10 publication completed

The complete research evidence was published through the connected GitHub integration on 2026-11-30. **The candidate did not pass general performance adoption; the draft is for review, and no production merge is recommended.**

## Actual delivery

- Complete-evidence publication commit: `5b0749b27531cf1b0a9fd060848bb7cbcde28a8a`.
- Remote branch: `research/33-read-intent-round10` in `nazozero/nazo-state`.
- [Draft PR #61](https://github.com/nazozero/nazo-state/pull/61), targeting the public F8 research branch; main was not merged.
- [F handoff in #42](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7268293610).
- [Completion update in #33](https://github.com/nazozero/nazo-state/issues/33#issuecomment-7268299911).

The remote complete-evidence tree `2a3b8578d1a94b7f37d2af632b3eed5703682b41` exactly matches the reviewed local tree at `6f1002b9356e18d97a454bf3e3dfc156deb1451c`. All 123 changed files, including exact binary archives, were represented by matching Git object identities. This status document is a subsequent documentation-only update; no measured input, raw observation or derived number changed.

## Source identity and publication mechanism

The actual measured source remains `1b8be0e032726016f4327ec70a4fd7781330f3de`, with normal ELF SHA256 `e0d9aa15e540a948b51a6e729e7560bcb5cf3aa36db3f10436461eeb2d1ccacc`. `audit/source/p10-measured-source.bundle` preserves the exact local measured commit graph with public F8 as prerequisite. The connected interface creates different publication author/time metadata; it does not imply recompilation, new measurement, or remote availability of the original measured SHA before importing that bundle.

The first local Git push failed because no noninteractive command-line GitHub credential was available (`could not read Username; terminal prompts disabled`). That was an operational authentication failure, not an automatic approval rejection. The already connected GitHub integration successfully created the exact blobs/tree, publication commit, branch, draft PR and issue handoffs. No permission or review rejection was bypassed.

F/U working trees were not modified, and no F9 unpublished research history was republished. The recommendation for this candidate remains **zero production lines adopted**; the 67-line candidate, tests and proof are retained solely as reproducible research.
