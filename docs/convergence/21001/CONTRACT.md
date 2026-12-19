# 21001 有界原生替换与删除合同

本源码提供下列四个公共方法。C 可以链接并运行 [最小字节夹具](../../../crates/nazo-state/examples/bounded_write.rs)。默认服务接入须依下列采用门与分别固定的检查点决定。[最初冻结的夹具合同](https://github.com/nazozero/nazo-state/blob/ed12cff7f682729ae020bfb4974e022b6c8030c6/docs/convergence/21001/CONTRACT.md)

| 继承输入 | 作用 |
|---|---|
| [89df60b5](https://github.com/nazozero/nazo-state/commit/89df60b57653f0ac139e5770e752e524cf85a49d) | F 的核心、服务和独立验收基线 |
| [569d3af3](https://github.com/nazozero/nazo-state/commit/569d3af3accc79f5dab7edb7f7f10b6504cebc5c) | 本分支采用 MGET 的 engine.rs、engine_tests.rs 和 resp.rs 三个原始 Git blob |
| [9725175a](https://github.com/nazozero/nazo-state/commit/9725175a4801e068e0dda012d093092887984478) | 接收 MGET 客户端、快照、性能及写边界证据。第二帧 ENOSPC 或键间 SIGKILL 可部分恢复；1–63 个 const 实例额外占用 1,937,408 字节 .text |
| [#81 组合配对](https://github.com/nazozero/nazo-state/pull/81#issuecomment-7320380831) | GET P95、P99 越线，继续保留独立性能复核项 |

## 原生接口

以下为公共签名；Store 沿用现有 K 的 Eq + Hash 和 S 的 BuildHasher 约束。DurableStore 沿用现有序列化与重开类型约束。调用方移动键和值，无 Clone 或 Copy 要求。

```rust
pub const MAX_WRITE_KEYS: usize = 64;

// Store<K, V, S>
pub fn replace_many_owned(&self, entries: Vec<(K, V)>) -> Result<(), TooManyWriteKeys>;
pub fn remove_many_owned(&self, keys: Vec<K>) -> Result<usize, TooManyWriteKeys>;

// DurableStore<K, V>
pub fn replace_many_owned(&self, entries: Vec<(K, V)>) -> std::io::Result<()>;
pub fn remove_many_owned(&self, keys: Vec<K>) -> std::io::Result<usize>;
```

* 以去重前的输入位置数计上限。空向量是核心无操作。持久层仍检查健康。超限完整拒绝；健康持久层返回 InvalidInput。服务应在构造向量及调用核心之前校验 RESP 参数个数、成对关系及现有帧边界。
* 替换按 Eq 合并相等键，最后一个值生效并清除旧 TTL。一次锁定所有相关分片，一次发布全部新值。删除对不同活键计数，所有键使用持锁后的同一可见时刻。已过期但仍驻留的键也被实际清除，计数为零。Sync 为每个不同的声明键记录 Delete，包括过期键和缺失键，沿用已有 remove 合同。
* Sync 的每个合法非空批次使用现有事务帧，将本批所有 Put 或 Delete 放入同一帧。确认遵循同步后确认。写入或同步结果不明时沿用 journal 故障合同，重开可见完整旧态或完整未确认新态。已确认的写入必须完整恢复。
* 当前服务协议仍接收最多 64 个参数。因此 C 可为 MSET 构造 1–31 个键值对，为 DEL 构造 1–63 个键。普通单键 DEL、已有静态事务和 MGET 使用各自原有接口。F 仅提供原生能力，C 维护服务命令及响应校验。
* 独占泛型对象从多条合法旧记录重开的既有边界继续适用。本能力沿用现有 WAL 及恢复器。

## 采用门

1. F 发布含实际方法的源码 SHA、Cargo.lock/manifest、rustdoc 合同和可从应用 crate 编译的最小示例。
2. 分片排序、完整批次发布、末值与 TTL、碰撞、原生所有权、panic/Drop 以及 EIO/ENOSPC/SIGKILL 的正确性和恢复证据通过复核。
3. 发布单键、静态事务和动态路径的配对数据，披露分配、内存、计时覆盖、体积和所有越线。出现产品条件反例时冻结反例并搁置相应采用决定。
4. C 在固定 SHA 运行 #82 的服务夹具，并单独作服务集成决定。
