# F 21001 · 有界原生原子替换和删除 Checkpoint

**功能通过，允许 C 在独立分支接入固定接口。F 暂缓放行默认服务路径。** 组合性能在先前的 #81 已独立结案。21001 的候选新增了有界的原子写入能力；其单键读对照、Memory 双键动态成本和 Sync 删除的 P99 触发性能复核。C 已直接基于相同 SHA 接入 21002 夹具，服务层有独立采用门。[#81 独立结论](https://github.com/nazozero/nazo-state/pull/81#issuecomment-7320380831) · [C 首次接口交接](https://github.com/nazozero/nazo-state/issues/82#issuecomment-7320465344) · [可编译源码交接](https://github.com/nazozero/nazo-state/issues/82#issuecomment-7320588553) · [C 接收回执](https://github.com/nazozero/nazo-state/issues/82#issuecomment-7320649124)

## 固定输入与功能边界

| 对象 | 身份 |
|---|---|
| 功能基线 | `ed12cff7f682729ae020bfb4974e022b6c8030c6`，继承 #81 和 #80 的三个 MGET 文件。已接收 `9725175a` 的全部 MGET 验收资料及逐键提交、const 长度展开反例 |
| [核心源码](https://github.com/nazozero/nazo-state/commit/c0e4b1f21f1eb214c9b0a956e886fdca0f468d61) | `c0e4b1f21f1eb214c9b0a956e886fdca0f468d61`，tree `728260d52c519299f9ed5c2f1de06ee32a287cb3`，Rust 1.100.0、Edition 2024 |
| 生产 Cargo.lock SHA-256 | `9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02` |
| [源码 manifest](https://github.com/nazozero/nazo-state/blob/c0e4b1f21f1eb214c9b0a956e886fdca0f468d61/docs/convergence/source-manifest.json) | SHA-256 `adfd4fd55b808b72a16736e7d33a2797d28885d3ff56d071c496e3b09715c772`（137 个输入） |
| [Draft #83](https://github.com/nazozero/nazo-state/pull/83) | `integration/21001-bounded-atomic-write`，基分支为 #81。此 Checkpoint 保存在单独证据分支 |

Store 与 DurableStore 各提供 `replace_many_owned(Vec<(K,V)>)` 和 `remove_many_owned(Vec<K>)`。前者替换全部不同键，最后一个相等键的值胜出，清除旧 TTL；后者返回同一可见时刻活键的去重计数，并真正移除过期驻留项。按去重前位置计最多 64 个。空批次成功，持久层检查健康。Sync 的每个非空批次只用一个原格式事务帧，每个声明的不同删除键均写墓碑。超限写入完整拒绝。既有类型约束、普通单键、静态事务、网络边界、WAL 和重开路径的字节身份均已核查。原生位置有上限，自定义泛型值的大小和 Serde 耗时取决于该类型。[准确签名和采用门](../CONTRACT.md) · [可运行的消费方代码](https://github.com/nazozero/nazo-state/blob/c0e4b1f21f1eb214c9b0a956e886fdca0f468d61/examples/bounded_write.rs) · [实现、所有权和空间复杂度审计](core-audit/AUDIT.md)

## 正确性与恢复

| 检查 | 观察 |
|---|---|
| 真同分片、真跨分片、同哈希不同键、重复、0/64/65 位置、缺失与过期 | Memory 和 Sync 常规集成 8 项通过。非 Clone 资源的所有权、原地址、析构时锁已释放，以及替换清除 TTL、过期实际删除和墓碑均有断言 |
| 用户代码失败 | 键或值序列化报错及 panic 保持原状态和 WAL；后续合法写及重开通过。另在删除已暂存第一记录时让第二驻留键的 Eq panic，两个输入对象析构时均能从另一线程读到原完整键对，两个原始截止时间完全一致 |
| 真实 ext4 上的 12 个失效案例 | 替换和删除各覆盖写头前 ENOSPC、部分 payload 后 ENOSPC、真实 fdatasync 返回成功后向调用方注入 EIO，以及三个终止边界。SIGKILL 分别位于部分写、已同步未返回、已确认。各臂只恢复全部旧态或全部新态；已确认帧完整恢复，不完整尾帧精确截断 |
| Sync 并发快照 | 单分片和实际跨分片分别 128 次替换 + 128 次删除，共 8,192 个快照、0 个部分状态；另有四次持锁暂停逐一检查读方等到完整结果，两个布局重开校验全空和第 129 代 |
| 完整 CI | 成功运行 manifest、fmt、Clippy、无默认 feature、persistence、全 workspace debug/release、release 构建、Linux 准入、目录同步错误、新批次 WAL 故障及 acceptance 工具测试 |

[常规测试与故障复现](correctness/README.md) · [12 个故障及 WAL 收据](correctness/faults.json) · [Sync 并发明细](sync-concurrency/result/receipt.json) · [完整 CI](https://github.com/nazozero/nazo-state/actions/runs/46712096763) · [CI 步骤与制品身份](correctness/ci.json)

## 六组正式配对

分组内先算比值，再取六对中位数。普通读、更新和静态事务比较候选对功能基线。新路径比较动态调用对相同语义的定长事务，Memory 以无逐请求时钟进程评估吞吐与 CPU，分配和全量延迟各有独立进程。Sync 两种 API 链入同一 ELF，采用同一逐笔计时及分配计数方式。每行单位是一笔完成的原生调用。

| 负载 | 吞吐 | CPU/操作 | alloc/操作，对照→候选 | P95 | P99 | P99.9 |
|---|---:|---:|---:|---:|---:|---:|
| Memory 普通 GET | 0.8606 | 1.1627 | 0 → 0 | 1.0000 | 0.9509 | 1.0274 |
| Memory 普通更新 | 1.0315 | 0.9690 | 0 → 0 | 1.0000 | 1.0000 | 1.0083 |
| Memory 静态二键事务 | 0.9841 | 1.0165 | 1 → 1 | 1.0000 | 0.9625 | 0.9759 |
| Memory 二键替换 | 0.7841 | 1.2772 | 1 → 5 | 1.2000 | 1.3750 | 1.2946 |
| Memory 二键删除 | 0.7780 | 1.2878 | 2 → 4 | 1.2727 | 1.2105 | 1.0955 |
| Memory 64 键替换 | 0.9719 | 1.0122 | 1 → 5 | 1.0066 | 0.8858 | 0.7133 |
| Memory 64 键删除 | 1.2808 | 0.7783 | 2 → 4 | 0.7992 | 0.6778 | 0.8498 |
| ext4 Sync 二键替换 | 1.0861 | 0.7992 | 4 → 8 | 0.8786 | 0.7090 | 样本不足 |
| ext4 Sync 二键删除 | 0.9816 | 0.9800 | 5 → 7 | 0.9693 | 1.1804 | 样本不足 |

Memory 的 324 个独立进程全部验证最终状态。每个尾延迟进程独立观测 131,072 次。普通 GET 吞吐与 CPU 四对不利，两源码的普通基准 .text 逐字节一致，源码因果尚未定位。两键动态替换及删除的 CPU 分别增加 27.7% 和 28.8%，两组均 6/6 轮不利。分配数包含调用方本次构造并交付 Vec 的成本。Memory 总共 14,155,776 个逐笔计时的调用，所有 Memory 单元的 RSS/PSS 配对中位数均在 1.05 内。完整数字另含单键动态替换和删除的负对照、所有单轮方向及阈值。[各组含 RSS/PSS 及所有不利项](memory/MEMORY_RESULTS.md) · [全部逐对数值](memory/ratios.csv) · [Memory 原始数据](memory/memory-raw.tar.xz)

Sync 的 24 个进程共完成 49,152 次双键调用，结束时 RSS/PSS 比值为替换 1.0025/1.0062、删除 1.0000/1.0021。删除 P99 的 1.1804 倍越过 1.10。每臂 2,048 样本，P99.9 留空。在额外四个独立计数单元，静态和动态两种操作各确认 32 个批次，均观测到 32 个成功的 WAL fdatasync。主机物理独占和掉电后的介质行为未经验证。合法独占泛型对象历史重开的已知限制继续适用。[Sync 收据、逐轮数据与重跑命令](sync/README.md) · [实际同步计数](sync/transitions.json)

静态普通和静态双键消费者两版本的实际文件长度与 .text 完全一致。只链接运行时替换和删除、可调用 1–64 位置的 Memory 消费者 .text 为 277,893 B，比同义静态双键消费者的 268,437 B 多 9,456 B；带调试信息的 release ELF 从 2,545,256 B 增至 2,640,256 B。产品源码未按长度展开实例。[ELF、.text 与尺寸原值](memory/sizes.csv) · [机器码散列](memory/text-receipts.json)
