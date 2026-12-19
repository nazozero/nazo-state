# Documentation

[English overview](../README.md) · [简体中文](../README.zh-CN.md) · [Contributing](../CONTRIBUTING.md)

## Start here

| Task | Guide |
| --- | --- |
| Embed the database in Rust | [Typed and borrowed access](integration/embedded.md) |
| Share data across interfaces | [Key identity, codecs and lifetime](integration/data-contract.md) |
| Start a server or select features | [Server configuration](operations/server.md) |
| Choose a write acknowledgement policy | [Publication, synchronization and recovery](operations/reliability.md) |
| Check a command or protocol limit | [Native commands](protocol/commands.md) · [Redis compatibility](protocol/redis-compatibility.md) |

## Development and verification

| Area | Reference |
| --- | --- |
| Implementation | [Workspace and module ownership](architecture/README.md) · [Rust conventions](architecture/rust.md) |
| Tests | [Test layout and fault injection](architecture/testing.md) · [Redis comparison](../tools/redis_compat/README.md) |
| Builds | [Official PGO and LLD release](../tools/pgo/README.md) |
| Performance | Benchmark methodology (`nazozero/benchmarks`, `nazo-state/`) · [Results and limitations](performance/results.md) |

## Historical records

[Engine design](architecture/engine-design.md), [native object semantics](milestones/native-semantics.md),
[phase one](milestones/phase-one.md) and [convergence evidence](convergence/README.md) describe
specific revisions. Use the current data and reliability contracts above for new deployments.
