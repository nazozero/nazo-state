# Session E: destination indexing source checkpoint

**Unvalidated source checkpoint, not an integration recommendation.** This
candidate has not been compiled or run locally. The new raw-projection oracle
and the reduced-capability cases remain unexecuted.

The starting point is PR #158 head
`3207c15d75d926846fde6d3e368d4de81a4dca3d`. Static review found four command
entry points using raw `commit_commands` for arbitrary destination replacement:
MSETEX/MSETNX, BITOP and private replay BITROAROP, ZRANGESTORE, and
ZUNIONSTORE/ZINTERSTORE/ZDIFFSTORE. The proposed four-line change selects
`indexed_commit`, whose existing backend implementations maintain document
projections with the logical write. Raw transactions retain their physical
restore, expiry and representation contracts.

`crates/nazo-state-server/tests/search_destination_admission.rs` uses APIs already
available at the frozen parent. It creates a real index and checks physical FD
projection rows independently of later query filtering or cache rebuilding.
The file is intentionally unconditional here: the frozen server has no `search`
Cargo feature and already links core Search. Adding a file-level server feature
gate would silently skip the regression on this independent branch. The later
capability-closure child must add that gate after declaring the server feature.

## Parent TCP observation

A single small correctness probe ran on 2026-12-11 at 17:22:00 Asia/Shanghai,
using C's clean frozen-parent server, memory mode, RESP2, one connection/reactor,
and nice 19. It did not run this candidate and is not performance evidence.

| Command | Parent response |
| --- | --- |
| `PING` | `PONG` |
| `FT.CREATE e-destination ON HASH PREFIX 1 e:destination: SCHEMA title TEXT` | `OK` |
| `HSET e:destination:doc title before` | `1` |
| `FT.SEARCH e-destination before NOCONTENT` | `[1, e:destination:doc]` |
| `MSETEX 1 e:destination:doc replacement XX` | `1` |
| `TYPE e:destination:doc` | `string` |
| `GET e:destination:doc` | `replacement` |
| `FT.SEARCH e-destination before NOCONTENT` | `[0]` |

**The eight-command probe did not reproduce a stale query result.** It confirms
the physical type-changing overwrite and an empty later query. It did not inspect
raw FD rows, so it neither proves projection cleanup nor establishes the proposed
fix's effectiveness. The independent raw-FD oracle and reduced-capability refusal
oracle are the next correctness gates; their results must determine acceptance.

The retained evidence is
`/workspace/scratch/8723926469fb/validation/destination-tcp-parent-smoke.json`,
SHA256 `6501b4450cd23794e24d42e73c787cab9fc2a7144e53295512d38550d75a29be`.
C's manifest is
`/workspace/scratch/8dd9d871cc6a/builds/parent-ci/manifest.json`, SHA256
`2d82dba150686aa26cd3c2200674a4617d64fe8c4f39a2589096198c37c94af1`.
The actual server SHA256 matched its manifest:
`6892322a5eb96491e80370ec5786e8ac67c545f5b161282b353c08651d771062`.
Its CI release build used Rust 1.100.0, ThinLTO and server codegen-units 128;
these build settings are recorded only for correctness provenance.

Source-manifest freeze/check and whitespace/format checks are source consistency
checks. They are not evidence that this candidate compiles or passes its tests.
