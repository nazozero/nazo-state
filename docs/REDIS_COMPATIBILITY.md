# Redis command compatibility

Nazo-State implements Redis-style commands and RESP2/RESP3 on its native storage
engine. Redis 8.12.0 is the behavior reference for supported commands. It is not
a specification for Nazo-State's storage layout, persistence files, allocator or
execution model. A command whose contract conflicts with the native architecture
is explicitly unsupported; it must not silently acquire different guarantees.

## Native persistence is authoritative

Memory, Write and Sync retain the contracts in [RELIABILITY.md](RELIABILITY.md).
Write and Sync recover from the native WAL and checkpoints. Redis AOF files,
manifests and a leftover `dump.rdb` cannot replace that recovered native state.
An independent RDB snapshot or replication wire codec does not change the native
recovery authority.

`NZSYNC` confirms a native completed prefix. `NZCHECKPOINT` performs the native
checkpoint. These operations retain their native errors, ordering and durability
guarantees. A Redis command, Lua replication selector or optional network feature
cannot disable native logging or weaken a successful Sync acknowledgement.

| Redis-specific capability | Nazo-State boundary |
| --- | --- |
| Redis AOF files, manifests, replay and rewrite | Unsupported; no second persistence log or startup replay |
| `CONFIG SET appendonly yes` and AOF-specific runtime settings | Explicitly rejected |
| `CONFIG GET appendonly` / `CONFIG SET appendonly no` | Disabled diagnostic / harmless disabled setting; does not select native durability |
| `BGREWRITEAOF` | Explicitly unsupported; use the native checkpoint when that is the intended operation |
| `BACKUP` | Redis AOF backup protocol is explicitly unsupported |
| `WAITAOF` | Explicitly unsupported; native prefix confirmation is not Redis AOF sequence/FACK compatibility |
| `WAIT` | Tracks the supported replication acknowledgement contract; it does not imply Redis AOF persistence |
| Lua `redis.set_repl(redis.REPL_AOF)` | AOF-only propagation is unsupported; replication controls do not bypass native durability |

Native Write/Sync still apply when a TCP or embedded command mutates the store.
`INFO` reporting AOF disabled is compatible with native persistence being enabled:
they describe different mechanisms.

## Validation and declared limits

The command inventory is a reference inventory, not a claim that every discovered
Redis capability is implemented. The validation tools distinguish:

- **Verified behavior:** the precise commands, options and modes exercised against
  the reference, including their return types and state changes.
- **Intentional incompatibility:** an explicit architectural boundary such as the
  AOF capabilities above, checked for a clear rejection and absence of side effects.
- **Known differences:** a supported scope still differs in a recorded observation.
- **Uncovered behavior:** no sufficient behavior test has been performed.

An intentionally unsupported command is not counted as a successful Redis
differential observation. Its result is reported separately. Native recovery,
transaction, replication and fault checks remain required. Existing Redis AOF
experiments are historical evidence, not an implementation or release gate.

Equivalent command results do not require matching Redis's internal object
encoding, tree layout, allocator accounting or unspecified ordering. Stable
semantic differences remain visible; reference nondeterminism is recorded rather
than hidden by sorting replies or discarding candidates.
