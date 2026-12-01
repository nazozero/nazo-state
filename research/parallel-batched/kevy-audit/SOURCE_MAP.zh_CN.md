# 固定源码索引

来源：本地缓存的官方 registry 7.0.0 与官方 Git checkout。下面的外部链接固定到已经读取并记录指纹的 commit；不是跟随 `main` 的动态链接。完整 SHA-256 在 `source-manifest.json`，反例最初的 12 文件 registry/check-out 对照另保留于 `probe/source-fingerprints.json`。

## Embedded / Persist

以下 GitHub 链接固定到 registry 声明的 `e756b61f68c90f889757914eed4ebe608e1ea0dd`。这 12 个已核对文件在 c9ab549 checkout 的字节相同，因此行号可直接对应。

| 编号 | 符号、位置 | 用途 |
|---|---|---|
| E1 | [store.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store.rs) `Shards` 34–37，路由/锁 403–420；[shard.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/shard.rs) 1–8、169–190 | 每 shard RwLock 与独立 AOF；`atomic` 的 shard 0 边界 |
| E2 | [ops.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops.rs) `set` 31–36；[store_glue.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/store_glue.rs) 48–51、82–84；[aof.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/aof.rs) `append` 333–379 | 普通写先修改内存，在 shard guard 内走 Always flush + sync |
| E3 | [ops_atomic.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops_atomic.rs) `atomic` 395–419、`commit_group` 480–498；[ops_atomic_all.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops_atomic_all.rs) 386–410、`commit_group_all` 467–495 | 闭包 Err 的 undo、闭包 Ok 的提交；跨文件 `end_group` 顺序 |
| E4 | [aof_txn.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/aof_txn.rs) 36–38、77–139 | BEGIN/COMMIT、旧 v1 边界、`begin_fsync_window` 与 `end_group` |
| E5 | [replay_walk.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-persist/src/replay_walk.rs) 171–202；[shard_restore.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/shard_restore.rs) 18–47、145–169、186–202 | 单文件事务缓冲重放，各 shard 独立恢复；Always 禁用 staging/mmap append |
| E6 | [ops_pipeline.rs](https://github.com/goliajp/kevy/blob/e756b61f68c90f889757914eed4ebe608e1ea0dd/crates/kevy-embedded/src/ops_pipeline.rs) 196–205、211–215 | 实际调用 facade，不以“batch fsync”注释代替窗口实现证据 |

## Server

全部固定到 `c9ab549dad6970f1ab4816b97e5ef306cb5aef16`。本目录未执行 server benchmark 或 server fault probe。

| 编号 | 符号、位置 | 用途 |
|---|---|---|
| S1 | [aof_writer.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-rt/src/aof_writer.rs) 94–155、222–292、331–346 | 每 shard writer；append/sync 覆盖；失败不推进水位；一 lane 最多一个 fsync 在飞 |
| S2 | [shard_flush.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-rt/src/shard_flush.rs) 258–350；[uring_aof.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-rt/src/uring_aof.rs) 144–208、227–260、286–302 | connection/cross-shard response 水位门控；io_uring 偏移、短写与 DATASYNC 覆盖 |
| S3 | [inbox.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-rt/src/inbox.rs) 94–101、159–200 | reactor fsync-only window 与真实事务 marker 的独立入口；错误日志分支 |
| S4 | [exec_txn.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-rt/src/exec_txn.rs) 1–5、96–135 | EXEC marker 只包本地 AOF append，queued commands 可以跨 shard fan-out |
| S5 | [exec_dispatch.rs](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/crates/kevy-rt/src/exec_dispatch.rs) `post_write_housekeeping` 341 起 | 命令执行之后的 AOF/通知处理；不能把回复门控等同于 Nazo 持久后发布 |

官方 [persistence.md](https://github.com/goliajp/kevy/blob/c9ab549dad6970f1ab4816b97e5ef306cb5aef16/docs/persistence.md) 的相关位置为 123–162、396–401、553–570。文档措辞与运行路径需要一起读；本审查对跨文件原子性的判断依赖 E3/E5 和实际反例。

## Nazo：用于语义对照的固定版本

| 编号 | 固定源码 | 用途 |
|---|---|---|
| N1 | af3f425 的 `src/commit.rs:40–73,117–140`、`src/journal.rs:104–119,178–225`、`src/durable.rs:221–244,320–325`、`src/store.rs:446–509` | serial 自然合批，单事务一 CRC frame，声明锁覆盖持久前回调再发布；错误需重开 |
| N2 | 828c736 的 `src/parallel_commit.rs:16–50,85–131,179–205`；同版 `src/durable.rs:111–129,269–301,369–382`、`src/store.rs:446–509` | 双 lane 调度，`completed/ahead/assigned`，完整事务 LSN，健康检查与失败传播；原有锁/发布顺序 |
| N3 | 828c736 的 `src/parallel_journal.rs:18–24,40–117,136–225,275–310` 与 `src/journal.rs` | 权威 snapshot/cutoff，48 B lane base，严格格式验证，两个 cursor 的有界内存归并，checkpoint 安装顺序 |

这些 Nazo 文件的摘要指纹在 `source-manifest.json`。`faults-v1` 的二进制指纹另列于完整 REVIEW 第 8 节：提交身份、源码身份和已执行二进制身份不互相替代。
