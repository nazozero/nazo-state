# Retain the real baseline failure and correct its Lua error oracle

Dedicated run `48775713623`, job `149950937001`, built common parent
`a6fc6a162af3360e3ffa1af51d4d8ab959d6ecf7` successfully. The first exact public
test exited 101 (zero passed, one failed, five filtered): `lua_runtime.rs:195`
expected the bulk value `before` but EVAL returned the argument-type Lua error.
The quota test exited 0 (one passed, zero failed, five filtered). Neither test
timed out. The failed parent stage stopped all candidate/public and private
stages; no later test may be counted as executed by that run.

Artifact `16519961047` is retained unchanged. ZIP SHA256:
`a5f9ed51f5370b4514c4cac08613a040f07faa7b326aa40bc3bee7251b299c70`.
Independent verification checked 127 members' CRC and all 125 indexed members'
byte counts and SHA256. Separately, candidate `ad24877f` Engine run
`48775713501`, job `149950941300`, actually executed the full `lua_runtime`
target: five passed, one failed at the same assertion with the same error.
That observation does not execute the excluded runtime's private tests.

## Original expectation and source boundary

The parent's `vm.rs` calls `api::arguments(lua,args)?` before dispatch and before
the protected native `Frame::Error` branch. The table argument is rejected by
`api::arguments` with `ERR Lua redis lib command arguments must be strings or
integers`. Thus `redis.pcall(...,{})` raises a Lua error instead of returning the
Redis error table that the original oracle expected. This conclusion concerns
the actual frozen parent source and observation, not another implementation.

Only this error-catching boundary changes. The revised test wraps the call in
Lua `pcall`; it requires failure and a string containing that specific argument
error. After collection, the original key must still be exactly `before` and
the other MSET key must remain absent. Binary values, aliases, numeric cases,
RESP2/3, quota checks, test names and the exact execution gate stay unchanged.
The three private tests and all production code are unchanged. This does not
accept an arbitrary error or weaken the no-partial-write assertions.

Revised common parent: `c626b99265f885f7b102d467f12f667b49a18876`, local
`cdc11cf4`, descended from the original common parent. Both arms have identical
public source SHA256
`58c1e73b45dda3f77401174754e42d87a169861b7a3e6d40d97976e78d1fa808`.
The original file remains recorded with SHA256
`933084c54778597c46f5b61b98cc78a138c89c066f2b094d55c687c94e0362e4`.

The revised seven-execution gate awaits actual results. The independent
performance study retains its original production pair and driver. This test
repair does not justify repeating or selecting performance data.
