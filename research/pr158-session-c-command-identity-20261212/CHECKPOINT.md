# Session C — command identity checkpoint

- Main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
- Frozen parent: `bbf4bf8bc3e8bc0b1d346f44b79352cefddc9c68`.
- Product: `52a61497e3289aeb0942f1f1e42feaea0a868a24`, tree
  `cafbaf33626e13fe620c903b28eec669b91b8893` (local aaa0548c is same tree).
- Branch: `research/pr158-session-c-command-identity-20261212`.
- Status: independent static review passed; compiler, runtime and performance
  gates pending. No adoption. A integrates; C does not merge or open another PR.

## Mechanism and limits

Bound borrowed Args lazily shares its root command identity between connection
routing, native dispatch and final statistics. Compiled metadata supplies the
canonical ASCII uppercase word. Ordinary successful GET/SET/MGET already had
one root lookup; this candidate moves and reuses it, not multiple catalog scans.
It trades repeated folding/copying for Cell state, catalog checks and static
canonical bytes. All costs require measurement.

Args representation/construction, arity/error handlers, ACL scope, pause,
observer ownership/clock reads, tracking, effects, WAL/ACK and reset counters
are unchanged. Unknown/binary names and the existing 32-byte native bound
retain their paths. Queued/grouped/deferred observations still cancel.
The cache rechecks the current catalog on every root use: process-global
Sentinel initialization may coexist with an existing embedded connection.
Child lookup keeps its own original catalog observation. Raw Engine entry
points carry no bound command and add no mandatory catalog lookup.

## Evidence / inherited decisions

- Static source/route review and formatting passed; newly added tests are not
  yet execution evidence. Product changes eight source files plus manifest.
- Earlier C checkpoint: `3da342a57a20301d21f4f5f7d64b286ebff8e885`.
  Effects HOLD; Counter HOLD; MGET REJECT. Do not repeat those panels or TCP26.
- Parent push CI `48920364670` and PR CI `48920369016` succeeded.
  Parent Redis behavior `48920368978`, job `150457787532`, failed only
  client pause/expiry admission step 29. Actual traceback was not obtained;
  the browser requires sign-in. Do not assert the concrete runtime difference
  or zero differences from static comparator inspection. A was notified.
- Pause retained-turn is A's old R3; no new candidate. Direct unchecked Args
  slicing is rejected without a closed payload/span invariant and codegen proof.
- H owns nested observer and access/admission follow-ups; A owns shared lifecycle
  and CPU sampling. No C local build/load or 655 session. Shared heavy lock and
  other sessions' artifacts are untouched.

## New default screen / next

ARM only, two distinct physical server cores and two separate client cores;
12 TCP cases, four shared AA pairs and four identity AB pairs (192 windows).
Real default O3/ThinLTO/debug1/CGU1 and eight-case oracle gates are inherited.
Count all server/client CPU and mark client capacity limits; no automatic
adoption, retries, AA subtraction, pooling or removal of negative cells.
Record complete ELF separately from section sizes and build child max-RSS;
parent dependency build versus candidate reuse is not an isolated build ratio.

Publish the frozen study, run isolated CI, read only new small summaries and
exceptions, then decide. A positive TCP screen still needs embedded/API
performance controls and validation on A's eventual composed PR tree; a
negative screen can reject this leaf without expanding the study. Severe
main-to-PR ordinary TCP regression remains unresolved.
