# Exact 7b → 0a4 idle KV WAL and transport source proof

This is a source derivation for the declared fixture. It is not fitted to an
observed WAL length. `source-bound-proof.json` freezes all twelve relevant source
files, their Git blobs and SHA256, at both exact product commits. The runtime
preflight checks both sets against those frozen values before any build.

The shared driver is the unchanged `1068c4c3…` source from `cf95c20e…`.
Its `plan("kv-get"|"kv-set")` constructs an empty-sample KV plan; setup is only
missing `DEL g:kv` and `SET g:kv X`. It returns before TS, TopK or HLL fixture
construction. Four warmup batches use the same GET or two-SET plan. `final_check`
returns after the KV GET branch. The optional reopen argument is handled before
the setup loop, so reopen performs only GET. Full capability compilation is
retained in every product and Commands driver; no capability is initialized by
this particular KV fixture.

The key has four ASCII bytes. X and Y each have 32 ASCII bytes. There is no TTL,
escape prefix, DB prefix, schema/index, concurrent writer, script or transaction.
The new source was read at the actual 0a4 paths, rather than reusing an old proof
label. `database.rs` borrows ordinary DB 0 keys; `encode_string` borrows these X/Y
values. The full-service exact SET fast path in `engine.rs` calls permanent
`db.put`, with no TTL. With search compiled, an empty native search cache does not
match this key and adds no projection write. `indexing.rs` selects the native
search updater; its empty-cache branch returns one ordinary key update.

`durable.rs` opens new `open_with_shards_and_clock` stores with parallel=false.
`route.rs` chooses the original journal for a new path and uses no extra prefix.
`Operation::Put` serializes key, value, absent TTL and no-evict bool. `encode_put`
serializes a one-operation slice; `commit.rs` forwards that payload to the
ordinary journal. `journal.rs` has an eight-byte `NZSTATE1` file magic and
20-byte frame header. Its short stack-buffer branch writes only the populated
slice, not a 128-byte padded block. Sync admission/leader scheduling changes no
payload fields. A Sync original-put lane also retains this ordinary frame.

All lengths and discriminants here use one Postcard varint byte. Each SET is:

```
20 header + 1 operation count + 1 Put tag + 1 key length + 4 key
          + 1 value length + 32 value + 1 absent TTL + 1 no-evict = 62 bytes
```

A timed SET batch is Y then X, so its exact maximum is 124 bytes. Even charging
one missing-key Delete frame conservatively (27 bytes), initial magic/SET and
three additional untimed post-measurement SET-Y/SET-X captures total only
`8 + 27 + 62 + 3*124 = 469` bytes outside the completed-batch count. The declared
1 MiB setup plus 256 bytes per completed batch therefore covers all controls and
all four warmup batches, without changing the original measurement cap formula.
GET's setup is at most `8+27+62=97`, below its 8192-byte declaration; all its
timed/final/reopen and wire-control requests are reads. Successful Windows are
checked against both the 512 MiB limit and this formula before/after reopen.
An excess preserves failure and state; the runtime does not enlarge the bound.

Actual service and embedded storage constructors retain the same ordinary modes
`memory`, `write`, `sync`. No `*-group` mode or database translation is introduced.
WAL logical length, hash and stat are evidence; filesystem/device write
amplification and loss-of-power behavior remain outside this proof.

## Existing distributed transport

The frozen `query.lua` and request-building source are identical across the two
arms. `collect` opens a new `TcpStream` for each peer query. In this fixture peer
passwords are empty and DB is 0. QUERYINDEX has mode 0 and skip_denied=false,
therefore one EVAL_RO frame. MGET/MRANGE send MULTI, ACL GETUSER default, EVAL_RO,
EXEC in that order. Every captured EVAL_RO script is hashed against these exact
source bytes and uses zero explicit keys. The Lua implementation's large-time
and irregular-value branches can return DUMP representations; the harness keeps
the actual full peer bytes and requires the complete public response and all
local timestamp/f64/DUMP states to match the separate baseline oracle. It does
not require packed/v1/v2 frames or assume all peer payloads are sample arrays.
