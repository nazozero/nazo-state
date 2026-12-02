# AES-CMAC 密钥准备复用筛选

结论为停止该候选。把密钥专属工作移出逐笔读取能稳定减少同一种 CMAC 的成本，两个定向公开 API 工况仍落后于默认 RandomState。

固定 `726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63`，使用 Rust 1.100.0、Edition 2024、RustCrypto `cmac 0.8.0` 和 `aes 0.9.4`。`prepare_reuse.py` 校验官方发布 crate SHA-256 后在隔离源码树改名并补丁。原依赖继续链接在同一个对照 ELF。锁定生产引擎源码原样使用，研究模块通过已有 `BuildHasher` 和完整 `Store::read` API 接入。

## 正确性和实际工作

旧 RustCrypto CMAC 在每次 finalize 调用 AES(0) 和倍乘派生子密钥。候选在初始化已扩展密钥的模板时做同样操作。`hash_one` 借用该模板的 AES 调度，保留逐笔 `Hash` 全字节输入、块缓冲、消息 AES、padding、最终 XOR 及取最左 64 位。常规 `build_hasher` 产生拥有状态的等价实现。两条 CMAC 各自使用完整标准算法。实验配对用同一个临时 OS 随机密钥建立两张表，使散列和路由一致。所有默认 Nazo 表按原逻辑抽盐。

- RFC 4493 四个已知答案均通过完整 128 位比对。额外对 0–257B 与每种边界拆分、空片和后续 7B 片段做上游全标签对照，共 33,535 个流。通用 `BuildHasher` 的两个入口也在 258 个长度上对照。
- 计数包装器实际转发底层 AES 块调用。对真实 `[u8;16]` 的 Rust `Hash` 捕获到 24B 字节流。旧流每笔加密 3 个块。新流建模板加密 1 个块，逐笔加密 2 个块，标签一致。计数在独立诊断阶段，性能运行调用无计数包装的真实实现。运行时 AES 硬件后端启用。
- 链接 ELF、实际报告、反汇编、补丁和锁文件均留存。可选 zeroize 的缓存子密钥清理分支保留在补丁，当前计时配置未启用该特性。 [RFC 4493](https://datatracker.ietf.org/doc/html/rfc4493#section-4) · [RustCrypto CMAC](https://docs.rs/cmac/0.8.0/cmac/) · [正确性收据](evidence/verification.txt) · [ELF 和源身份](evidence/identity.txt)

## 固定工量实测

两个案例均为 65,536 条 64B 值、256 分片和借用命中。每工作者每阶段 2,097,152 次，六个排列。同一 ELF、工作量、键数据、校验方式。吞吐和 CPU/op 来自无逐笔计时，尾部来自 1:16 采样，每阶段样本不少于 131,072。每个测量进程共享三个实验引擎，RSS/PSS 无可靠独立归属。

| 工况 | 对照 | 吞吐比 | CPU/op 比 | P99.9 比 |
| --- | --- | ---: | ---: | ---: |
| 64 键热集，单调用者 | 新 CMAC / 原 CMAC | 1.251 | 0.800 | 0.883 |
| 64 键热集，单调用者 | 新 CMAC / RandomState | 0.351 | 2.849 | 2.860 |
| 全工作集，四调用者 | 新 CMAC / 原 CMAC | 1.061 | 0.942 | 1.007 |
| 全工作集，四调用者 | 新 CMAC / RandomState | 0.538 | 1.860 | 1.106 |

新 CMAC 相对旧版吞吐和 CPU/op 两格均 6/6 领先，相对 RandomState 两格均 0/6。新 CMAC 的 CPU/op 热点为 51.3 对 18.0 ns。四调用者均匀命中为 165.2 对 90.4 ns。两格全部 72 阶段通过数据与样本收据。64K 四调用者限制在两个可见 SMT 核组（0–1、2–3），单调用者用逻辑 CPU 0。单机观察支持停止这一个标准库适配方向，不能据此断定所有安全散列或其它架构的排序。 [制订的计划](evidence/plan.txt) · [逐阶段](evidence/rounds.jsonl) · [配对绝对值、范围与胜负](evidence/ratios.csv)

## 复现

在包含冻结源码和历史夹具的仓库根目录运行 `bash research/native-read-path/cmac-reuse/replay.sh /path/to/new/stage`。需要 Rust 1.100.0、带 frozen registry 依赖的 Cargo、Python 3.12+、taskset、objdump、readelf。复现使用预先锁定的上游包和仅在 scratch 目录构建的同源补丁。实际 CPU 编号不同的 Linux 需统一调整执行脚本。调试路径会影响重建 ELF 的整体散列。
