# 会话 C：RESP3 consuming Vec 机制门证据

整理时间：2026-12-11 23:43:05 +08:00（15:43:05 UTC）。本目录仅封存已有证据；未重跑研究、编译或服务负载。

## 身份与完整性

- Actions run `48813523574`，job `150082948621`，artifact `16537723008`；研究 head `f736bcfcaf9d9dad07dc2c302a8d5978db6c68e0`，tree `aaa5dbfe`（短 SHA）。实际结果 `completed_mechanism_gate` / exit 0。
- 原 ZIP 为 1,247,084 bytes，SHA256 `ceaf5bff7e5a1f0c19d1d5dc64ab33c15d7b35794d0e7687f21773802237e297`，与 GitHub digest 一致；383 成员 CRC 全通过。完整 job log、API metadata 与下载校验均在 `raw/`，原 ZIP 保留全部实际源、命令、原始结果和日志，本目录不再重复展开。
- `independent/` 原样包含独立审计的全部 8 个文件。`audit.json` SHA256 为 `1dc1ffff51b30af3d86fd9d6b0b929509c9d5fc3992e46d1d52678ac83315008`；独立重算确认门结果，保留完整方法、生命周期、布局和来源检查。
- `preparation/` 的两份凭据保留准备时的原始字节；其中未编译/未执行字段描述准备阶段，不是随后 Actions 的状态。
- `manifest.json` 登记除清单自身外的全部 16 个文件的大小、SHA256 和来源；15 个外来文件逐一复制前后字节相同，README 为本次新建说明。

## 覆盖与观测

两 variant 各执行同一组 26 个唯一命名测试，总计 **52 次 exact 调用，仍是 26 个唯一测试名**。原 22-case probe 字节不变，各 264 行，共 528 行；两份对照中的 parent 原始计数相同，重复 parent 不是独立统计样本。独立布局 88 行、额外错误/drop 72 行分别保留，不混入原 22-case ledger。

比较对象是完整原 codec 的 parent `3207c15d75d926846fde6d3e368d4de81a4dca3d`；两实验 variant 基于产品 `3226f1cd42d45da09893312179d9f5096c01143a`，同一次真实八 features core O0 构建。完整模块测试 O0，mechanism/layout/error 二进制 O3、LTO off、CGU128。

| 原 44 配对路径 | Shrunk | Unshrunk |
|---|---|---|
| Requested-layout peak | 44 平 | 44 平 |
| Ready-live | 30 降、14 平；最多减少 8,176 bytes | 42 升、2 平；最多增加 16 MiB |
| Alloc + realloc 调用数 | 30 降、14 平；最多减少 18 次 | 42 降、2 平；最多减少 19 次 |

两个 variant 的独立 6 个错误配对，peak/ready/allocator calls 都相等，最终对象与字节平衡。实际布局为 Frame 32 bytes / align 8，span 16 bytes / align 8。

**Shrunk 的 42 条成功路径，相对 unshrunk 每条均多一次 realloc。** 这与显式 shrink 的记账一致，不是零成本。对原 parent，12 条小请求路径的 alloc 减一次、realloc 加一次，合计 allocator calls 仅持平；另外 30 条成功路径合计调用减少，2 条拒绝路径持平。不能把 alloc 减少单独写成 allocator 总调用下降。

## 结论边界与下一门

Shrunk 只通过这次机制门，可以进入下一门。候选源码 SHA256 为 `bc28fbdc4c420ddb0288f6438815218ff77302cc097542096f03431f165cb2ea`。归档交接时，产品候选 `bd9a93a2` 的独立 CI `48815056296` 仍在进行中；该 CI 的最终状态由后续检查点记录，本包不预先断言通过。

两实现仍将 payload 写入归一化 wire；被移除的普通 parser 原本按长度跳过 payload，并不再次复制 payload。这里没有测量物理复制量、allocator 内部 shrink/瞬态重叠、RSS/usable size、OOM 行为或服务成本。同地址不证明没有内部复制。error-ready 是 probe 显式 drop decoder 后的所有权点，不能替代 Connection 错误响应发送时的存活状态；ordinary GET 也只是 API 控制。

无全服务器/TCP 吞吐、P99、CPU、RSS 或服务收益结论，未据此采用产品。Unshrunk 的 ready-live 反例保留完整。原 3226 反例没有重算或与新样本混合。可执行文件、rlib 和依赖正文按原门约定未上传，归档保留的是它们的执行时身份记录，不能在本地重新散列缺失正文。
