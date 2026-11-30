# 给 F 的固定交接：#49 同步并发研究

父候选固定为 PR #63 的 `af3f425c13d345e168eddb91dec60ee53baee237`。
本分支是独立研究候选，不是对 F 的自动合并建议。

## 采用决定

**生产保留 af3f425；不采用 S1 或 S2 的持久化改动。**

S1 的主目标（四调用者、4 KiB，原定时闭环 harness）三轮吞吐配对中位为
0.978158×、CPU/op 为 1.167689×。S2 的事前门要求三轮吞吐均改善且中位至少
1.10×、CPU/op 中位不超过 1.05×；实测分别为 0.895178×、1.616073×，三轮吞吐
均更低，明确拒绝。完整正反格、测量范围及长尾资格保留在研究结果中。

最后的共同停止长尾计划 24/24 完成：5,771,202 次真实请求，96 个非空
role × request/API 人群各自至少 100,000 样本。单次 4 callers / 4 KiB 持续写
出现正向结果：同一 latency pass 吞吐 1.183105×，request P99.9 从 18.022 ms
降至 12.485 ms；CPU/op 同时升至 1.258844×。四调用者六格 CPU/op 全部升高，
混合负载也没有延续持续写的收益。这个单轮探索结果不覆盖原 screen、不提供
多轮稳定提升的确认，故不改变采用决定。完整资源与逐角色分位数见
[TAIL_RESULTS.zh_CN.md](TAIL_RESULTS.zh_CN.md)，第二份原件复核见
[TAIL_INDEPENDENT_AUDIT.zh_CN.md](TAIL_INDEPENDENT_AUDIT.zh_CN.md)。

设备控制支持同 inode 同步并发的可行性，并没有授予这两个引擎候选采用资格。
不能把本机的 2.30× 设备控制、#64 的 3.11× 四文件控制或两个不同环境的 Kevy
比值拼接成生产收益。当前结果没有证明 #64 的 65.2% 差距已被修复。

## 可以独立吸收的内容

1. **最低协调约束和反例。** 单个完整事务帧、受影响分片保护、先持久后发布、
   完成前缀与 checkpoint inode 身份；共享 writeback 错误游标不能只靠一个
   atomic failed 标志安全地提前 ACK。见 [ARCHITECTURE.md](ARCHITECTURE.md)。
2. **更准确的设备门。** 同一 inode / 多 inode、完整追加临界区 / 同步临界区
   分别对照，实际字节回读；不将四文件的改善预设为单 WAL 的改善。
3. **并发恢复 oracle。** START/ACK 全量外部账本、双见证原子性、前驱依赖闭包、
   完整恢复字节；并发调用不用串行 `ACK_count + 1` 上界。
4. **故障与负控。** 延迟 EIO、反序同步、短写、零写、同步/目录/句柄失败与提前
   ACK 负控；测试是协议验证，保留其实际故障模型。
5. **方法修正。** 分开吞吐和延迟 pass；每角色、每过程 P99.9 至少 100,000
   样本；固定工作不冒充恒定调用者服务；共同停止记录全部额外请求和最终 drain；
   保留逐次 RSS/PSS 数值与实际时间窗口。

吸收测试需要按 F 的目标提交检查私有状态依赖。公共 API 的并发 ledger/oracle
可独立使用；直接访问 S1 `active/sealed/written_through` 的单元测试属于该候选。
不要只移植“提前归还 Journal”的几行而漏掉错误汇聚和完成边界。

## 源码边界

本分支根生产代码固定 S1，便于重建和复验其全部证据。S2 另有精确源快照和相对
S1/af3f425 的 patch，没有替换根 S1。两个候选都没有改 WAL 格式、事务声明键集、
CRC、恢复顺序、TTL、目录独占或默认内存引擎。

独立重建入口：[s1.patch](candidate-patches/s1.patch)、
[s2-from-s1.patch](candidate-patches/s2-from-s1.patch)；摘要与三个应用方向检查见
[identity.json](candidate-patches/identity.json)。这些 patch 的用途是审查和复验，
不是生产采用建议。

| S1 生产文件 | SHA-256 |
| --- | --- |
| `src/commit.rs` | `95a5708e8ba55712b7e6c4ec6f304e3dd10d72087a56fe60c50682cba30cceba` |
| `src/journal.rs` | `a1936090d79a5778e34d83e63d6071aaa06175b0ce14d7750bfe28e4dddec305` |
| `src/durable.rs` | `0308a6a36a24788325be96e6150d488d7e58a242124eb9f8ddfbd0cbfbce62c8` |

`src/store.rs`、`src/lib.rs`、根 Cargo.toml / Cargo.lock / rust-toolchain.toml
与 af3f425 逐字节一致。Rust 固定 1.100.0、edition 2024，未降级。原 acceptance
源码同样保留；新增方法在本研究目录内。

## 审核顺序

先读 [研究摘要](README.md)、[独立数字复算](REVIEW_RESULTS.md)、
[故障恢复审查](faults/REVIEW.zh_CN.md) 和 S2 固定决定。然后检查整个分支相对
af3f425 的 diff，尤其只涉及持久化的三个生产文件以及新增测试的适用范围。

完整原件以一个带逐文件 SHA-256 的归档保存，常用摘要同时作为可读文件保留。
从新 clone 复核：

```sh
python3 tools/source_manifest.py check
python3 research/persistence-sync-concurrency/package_evidence.py unpack
python3 research/persistence-sync-concurrency/faults/verify_crash.py \
  research/persistence-sync-concurrency/evidence/fault-validation-v2/crash-ledgers
python3 research/persistence-sync-concurrency/review_results.py \
  --out /absolute/path/new-read-only-review.json
python3 research/persistence-sync-concurrency/review_results.py \
  --matrix-only \
  --matrix evidence/qualified-tail-steady-v2/00-mixed_tx-t4 \
  --matrix evidence/qualified-tail-steady-v2/01-changing_write-t1 \
  --matrix evidence/qualified-tail-steady-v2/02-mixed50-t1 \
  --matrix evidence/qualified-tail-steady-v2/03-changing_write-t4 \
  --matrix evidence/qualified-tail-steady-v2/04-mixed50-t4 \
  --matrix evidence/qualified-tail-steady-v2/05-mixed_tx-t1 \
  --out /absolute/path/new-tail-review.json
```

`unpack` 核对归档和每个成员摘要；已有文件只有内容相同才接受，不覆盖不同数据。
`review_results.py` 只复算已存在的收据，不重新运行性能。旧 ELF 的实际 SHA、完整
构建输入和方法快照仍保留自己的身份；没有把重新构建的 ELF 说成原测量 ELF。

重跑性能或故障时使用新的输出目录，并按各 README 的固定命令执行；所有构建、
测试和性能流程共用 `/tmp/nazo-state-round5-timing.lock`。该锁在 tmpfs 上不影响
数据目录必须位于真实持久文件系统的要求。

## 已完成的安全门与仍不可外推的部分

S1 的 13 类故障、5 场完整并发 crash ledger 及提前 ACK 负控通过。最终常规门
10/10 命令 exit 0：no-default 为 40 普通 + 2 doctest；all-features debug/release
各 83 普通 + 2 doctest；acceptance Rust 19；Python 11。ignored helper 不冒充
普通通过数，最终计数见 `evidence/final-correctness-v1/count-review.json`。

主 crash 原件包含 554 个 ACK，全部恢复；561 个恢复事务中的额外 7 个来自真实
在途调用，33 次竞争 checkpoint 完成。旧 v1 两项元数据更正、Rust 1.100 doctest
分类更正及新长尾方法的首次编译修复都明确保留，没有覆盖原始收据。

当前持久文件系统是本工作环境的 `/dev/vdb` ext4，并非 #64 的 CNB overlay。
物理独占、隐藏配额和控制器掉电保证未知；SIGKILL 与合成返回错误不等于物理掉电
或真实内核 writeback 错误注入。数据完整性通过、单轮合格长尾与多轮稳定改进是
不同的门，不能据局部正例授予全局采用。
