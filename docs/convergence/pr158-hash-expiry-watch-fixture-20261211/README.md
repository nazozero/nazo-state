# Hash field expiry WATCH fixture controls

## Original failure remains recorded

The Redis compatibility workflow at
[run 48737302376](https://github.com/nazozero/nazo-state/actions/runs/48737302376)
tested `fb0fb86b21dcc2c8d1f0062de34bdb768cdcc828` and failed its hash field
expiration comparison. The downloaded artifact archive has SHA-256
`b670e9f5729052b948102c955022bc47f4953b5ac2632f591b7d16c9017f20c1`.
`original-hash-expiry.jsonl` preserves its complete 913-byte member unchanged.
The member's SHA-256 is
`9b7e94afafcb9b8bb59070514026f5dec2bcc4e4e0a81f9570735e9d791c2910`.

The only mismatch in the active-expiry observation list was RESP3 observation
16, the complete-hash case's final EXEC: Redis returned null and Nazo returned
an array containing PONG. The preceding 16 replies matched. The reported
`matched: 0` compared the entire list; it did not mean that every reply differed.
RESP2 active expiry, both protocols' ordinary and passive cases, and the eight
Sync reopen observations matched in that run.

The original fixture enabled expiry before HPEXPIRE with a 40 ms interval, then
registered WATCH over another connection. It did not establish that the hash
still existed when WATCH registered. A scheduling delay or a durable
acknowledgement could allow complete physical expiry before registration.
Watching that already absent key can correctly leave a later PING transaction
valid. The original artifact has no event ordering evidence that proves this
was its cause. A missed invalidation after registration remains a distinct
possibility until tested in a controlled interval. The original workflow is
still recorded as failed.

## Controlled interval and negative control

Each existing partial/full case now disables active expiry before populating
the hash and setting the same 40 ms field TTL. After WATCH returns OK, HLEN must
still report the original physical field count. Only then does the fixture
enable active expiry and retain the existing HLEN polling, TYPE and
MULTI/PING/EXEC observations. No command writes this key between registration
and EXEC. Moving HPEXPIRE after WATCH would invalidate the watch independently
of expiry and is deliberately avoided.

The original 17 active observations and their order stay in a separate `rows`
list. Additional `controls` records check the exact RESP2/RESP3 null result for
expiry after WATCH. After the complete case has produced HLEN 0 and TYPE none,
a fresh WATCH and a transaction containing only PING must return PONG. The
negative control neither recreates the key nor changes a TTL.

DEBUG replies, successful WATCH registration and the physical HLEN prerequisite
are explicit fixture preconditions. A failure emits a distinct JSON record
with the peer, phase, expected and actual reply, and prior observations before
aborting. It is not classified as a WATCH result from a valid controlled
interval. Other control failures remain independent compatibility failures.

Both existing startup paths already permit DEBUG: the Redis reference uses
`--enable-debug-command yes`, as does the Nazo Sync-group server. The original
passive suite already used `DEBUG SET-ACTIVE-EXPIRE 0` successfully. RESP2,
RESP3, the ordinary/passive suites and the Sync reopen checks remain enabled.

## Validation status

This fixture-only change is based on the exact failed head. The fixture bytes
executed locally have SHA-256
`a0181412b62d0cb4279c0b4bed78cea4ca4e4a80ea0d87a8deb5014b7392dbbf`;
they remain unchanged after validation.

| Execution | Scope and result |
| --- | --- |
| Retained Redis 8.12.0 reference | RESP2 and RESP3 each produced the original 17 rows and 12 separate controls, all passing. |
| Retained Nazo default complete-feature O0 service, `sync-group` | RESP2 and RESP3 each ran `active()` once: 17 rows and 12 controls per call, all passing. Both lists equal the already saved Redis observations for the respective protocol. |
| Independent delayed-WATCH check on Nazo, RESP3 | A real control connection enabled active expiry before the complete case's WATCH and waited for HLEN 0 and TYPE none. The original WATCH was then forwarded unchanged. The fixture rejected the expected physical count 1 versus actual 0, and did not issue MULTI or EXEC in that invalid interval. |

The Nazo service was built from
`97c7b341c180ffe5d8d7e1d85f19f5dae00b3abc`, tree
`d915d465e05601a6613b002834ea890b9cdc05c4`. Its ELF SHA-256 is
`24cdc590e94a4f3401c4a580eecc78bb3d2e09a641a1b3573d176f9320b23306`.
The retained build used default complete features, O0, debug info 0, 512 codegen
units and no LTO, with debug assertions and overflow checks enabled. The
original build manifest and Cargo artifact feature lists are archived without
rewriting. The Redis ELF SHA-256 is
`94148347f59628d626796d8530e5ad16ae50fb2118a1529f27561c9e469156df`.

No exact fb0fb86 service bytes were available locally or in its uploaded CI
receipts. These local results establish the fixture and mechanism on the
identified older complete-feature service. **Exact fb0-derived published-source
validation remains pending CI.** They do not prove that the original CI failure
was a scheduling race, and the original failed record remains unchanged.

No product source was changed and no build or benchmark was run for this
fixture gate. Ordinary, passive and Sync reopen cases remain enabled in the
full script, but were not rerun locally because this change only affects the
active fixture. The saved Redis execution was compared without running it
again. The delayed-WATCH check used actual commands and replies; it fabricated
no responses. The test services used private data directories and ephemeral
loopback ports and were shut down after execution. These results are separate
from the other long-TTL fixture and its observations. There is no performance
acceptance or global correctness completion claim.

## Compact evidence archive

`evidence.tar.gz` contains 14 files, 358,088 bytes before compression and
44,362 bytes compressed. Its SHA-256 is
`18baa40783f33b9e75de3a350e10da3092b46a0014b8ccd7de42d1b36e6934d5`.
`evidence.json` records the archive and every member's full SHA-256 and byte
length. All original file contents were copied unchanged; normalized archive
metadata does not alter those bytes.

The archive includes the saved Redis result, the complete Nazo report and
read-only comparison, all three actual request/reply logs, the explicit
precondition-failure stdout, the original retained-service build manifest, and
the exact fixture/runner plus required harness sources. It omits the service
ELF, transient WAL files and empty stdout/stderr files. The independent
913-byte historical CI failure stays directly accessible beside this README.

| Archive member | SHA-256 |
| --- | --- |
| `reference/active.jsonl` | `d73743f9a15b4b5b06852e77907b823ddd9a8345483e53ae90aaf8dc68102f79` |
| `nazo/report.json` | `c03e18588d4145c7f8007a86f54092ba23f94a1e6f5a34ce70bbf8e192e1c283` |
| `nazo/review.json` | `7c8a61729763ea5df8fd0917cb32a10fd49319ed4734deb6e21cd984fdb4de44` |
| `nazo/build-manifest.json` | `5d117484b83264bb54e72f0061b5de53749ce2b460583cd14059c163144d199f` |
| `source/run_expiry_watch_nazo_97c.py` | `ec6ee5234c06e6e1bf9eeeb6d43b148af235f286017fb999b45866eb2d3866e0` |

The raw reports retain their execution-time uncommitted-candidate label and
absolute source paths. Their fixture digest identifies the same bytes now
prepared for publication; source copies inside the archive preserve them
independently of those paths.
