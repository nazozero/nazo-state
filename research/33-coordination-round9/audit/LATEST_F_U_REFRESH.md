# P9 结束前 F / U / S 只读刷新

读取切面：2026-11-30 01:09:34 UTC；通过 GitHub connector 重新读取 #42/#51 全部评论、#42 当前首段、PR #58 的元数据/文件清单/两个生产文件 patch、固定源码下的 PLAN/PERSISTENCE_AUDIT/build receipt，以及 PR #60 元数据。本审查未修改外部状态、未运行 U9 或 S 实验，也未改 P9 冻结输入。早先恢复记录仍以 `RECOVERY_F_U.md` 原样保留。

## 精确身份及公开完成程度

| 项目 | 本次确认的固定身份 | 本次可支持的状态 |
| --- | --- | --- |
| F 当前接收端 | `cb6b816923bd6f074599e7eda7afed3dea2df7d5`，`research/42-complete-engine-round8`，Draft #52 | #42 首段仍为 F8；未出现替代它的 F9 固定验收头。F8 组合仍不晋级默认。 |
| U9 当前公开头 | `03d81b36cfb2a50a06f1203fb84f7b0faf3116e4`，`research/tail-stability-round9-20261130`，Draft #58 | PR base 精确为上述 F8；open、draft、未合并。公开头含计划、构建/测试/9 项 preflight，PR 无新增评论；完整正式结果尚未随该头发布。 |
| U9 本地编译准备身份 | `b5d51f72e94a8eac814edb564441b734d215f22f` | #51 作者声明与公开 `03d81b36…` tree 相同；本审查没有本地取回两 tree 独立比对，不把声明升级为独立构建结果。 |
| S 最新完成包 | `3c2654717879c3f3565288e85cf4969f7d517790`，Draft #60 | PR base 为 `fea801e0e62a8936300f9520768d37836c7986ab`；最新 #42 交接明确三文件研究候选、完整矩阵后仍不默认采用。 |

来源：[F 当前首段](https://github.com/nazozero/nazo-state/issues/42)、[U9 发布评论](https://github.com/nazozero/nazo-state/issues/51#issuecomment-7265376928)、[PR #58](https://github.com/nazozero/nazo-state/pull/58)、[S 最终交接](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7265827226)、[PR #60](https://github.com/nazozero/nazo-state/pull/60)。

U9 最新协调评论报告：新单键 sync cohort **12/12** 成功，实际 checkpoint I/O gate **10/10**、独立检查 **49** 通过，**78+6** 个预注册有限组继续串行执行；尚无性能采用结论。该评论是当下作者状态通报。本次读取的公开 #58 文件列表没有这些完整正式 raw/最终数值包，故本审查不将上述计数声称为已独立重新计算，也不从未公开数据取性能倍率。[最新协调评论](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7265634449)

## U9 已公开生产修改和二进制绑定

U9 只改 `src/durable.rs`、`src/commit.rs` 的 checkpoint 路径及相应测试。完整表 snapshot 仍在全 shard 写锁下编码；销毁借用 `operations` 后，进入 committer 取得 journal 所有权并安装 `Leadership` unwind guard，再释放 shard guards，最后进行文件 I/O。持有 journal 的 checkpoint 无需重新获取 shard。后续 append 必须等待它；publication/ACK 仍在既有 durable ticket/sync 协议之后。第二 checkpoint 可能在持有全部 shards 时等待第一个的 journal，所以**并发 checkpoint 仍能重建普通读阻塞**，没有声称全局阻塞已经消失。

公开源码明确在 journal 不可用时循环等待既有 condvar，每次复查健康状态；若 pending append 非空则拒绝非法内部 checkpoint 准入。领导权 guard 在释放 shards 前建立，使 release unwind 与 I/O 失败按现有 fail-closed 路径归还 journal、唤醒等待者。公开测试包括 queued append 的 ACK 顺序、两个 checkpoint、失败、release unwind、非法 pending 以及恢复顺序。

[commit.rs 精确源码](https://github.com/nazozero/nazo-state/blob/03d81b36cfb2a50a06f1203fb84f7b0faf3116e4/src/commit.rs) · [durable.rs 精确源码](https://github.com/nazozero/nazo-state/blob/03d81b36cfb2a50a06f1203fb84f7b0faf3116e4/src/durable.rs) · [U9 固定计划](https://github.com/nazozero/nazo-state/blob/03d81b36cfb2a50a06f1203fb84f7b0faf3116e4/research/tail-stability-round9/PLAN.md)

构建收据给出：Rust **1.100.0**、release/thin LTO/codegen-units=1；U9 parent ELF SHA256 `84da695368d0fc3d4ace097d1eb0bebb10c0f11850ac7c071326e996ff49aa1c`，candidate ELF `268493467668f7fc47e4cf33827cae1a79477a83e00f270732f8a736ec4f93d3`。二者 `src/store.rs` SHA256 均为 F8 的 `7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae`；candidate commit/durable 源码 SHA256 分别 `b6c68f5f4101e9af4230a63a630134d4f83b0f3295e2b771be5d4fd500dc0d11`、`31641e69981fcdbabe4fccdd898d326b5b4c99118fe9d902e0b5a365af6fa21b`。这是公开构建收据的身份核对，本审查未重新执行其构建或验证远端 ELF 文件。

[U9 build receipt](https://github.com/nazozero/nazo-state/blob/03d81b36cfb2a50a06f1203fb84f7b0faf3116e4/research/tail-stability-round9/results/build/receipt.json)

## 与 P9 的组合边界：源码上互补，组合尚未验收

P9 只在 `Store::transact` 取得完整锁集**之前**释放一次受阻前缀；它保留 F8 的完整锁集下 lookup、FnOnce、TTL、持久化、发布和生命周期顺序。U9 则在 checkpoint 已完成全锁 snapshot、获得 owned bytes 及 journal 所有权**之后**释放 shard。二者修改文件及协调阶段不同，公开 U9 `store.rs` 仍等于 F8，没有偷偷带入 P8 逆序释放或 P9 准入。

从公开源码可作的组合推论是：P9 不引入新的 journal→shard 获取边；U9 journal owner 在 I/O 阶段不再取 shard，因此没有因这两处修改直接产生新的相反锁序。必要的 durable publication 等待与两键/全 256 键原子性仍需原合同。**这只是源码级兼容性推论，不是组合后的编译、生命周期、fault/recovery 或性能 gate。** F 如审议组合，应仅按 hunks 合入并给新 source/ELF 单独验收；P9 数字不代表 U9 或 P9+U9，U9 的进行中数字也不充作 P9 验收。

P9 的一次 fallback 仍会重新按原升序阻塞获取完整锁集，可能再次持有前缀；U9 的第二 checkpoint 也仍可能阻塞读。两者都没有证明非阻塞、无饥饿或普通读取 P99.9 的一般性界限。

## 必须同时继承的反证与测量合同

- U9 的最新公开计划再次明确：旧 U8 三条 memory mixed20 是普通单键 read/insert，**无 checkpoint、事务、maintenance 或 WAL**。P9 对事务的改善不能直接解释或宣称修复这三条尾部异常；P9 bytes mixed20 是独立无事务回归控制，其固定批次 closed-loop 合同也不同于 U 的 fixed-arrival 合同。
- U8 `d97179f6e91dece403cab8a4dd0498abdec0f0fb` 的 86/93 与 7 missing、upgradable checkpoint 不采用结论保持历史身份；新 U9 sync 12 条不是回填旧缺口。
- 新 U9 与 P9 均报告当前 AMD EPYC9V74 guest，不能与旧 Xeon 数据合并作跨轮倍率。共同 `/tmp/nazo-state-round5-timing.lock` 覆盖编译及每个完整 setup→measure→teardown，逐进程释放；advisory 协作不等于物理独占证明。不替换锁 inode、不按未知持有者 PID 终止作业。
- S 最新交接明确 152/152 完成后仍无无条件可吸收的 WAL 优化：single64 吞吐、fixed4KiB 吞吐/CPU、mixed50 P99.9 仍有反向；其 F8 接收 gate 只有正确性，没有 F8 完整性能矩阵。P9 不借用这些局部/跨 source 性能结论。

[U9 persistence 继承审查](https://github.com/nazozero/nazo-state/blob/03d81b36cfb2a50a06f1203fb84f7b0faf3116e4/research/tail-stability-round9/PERSISTENCE_AUDIT.md) · [S 最终固定 handoff](https://github.com/nazozero/nazo-state/blob/3c2654717879c3f3565288e85cf4969f7d517790/research/persistence-regression/F_HANDOFF.md)
