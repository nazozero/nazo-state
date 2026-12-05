# 复现与身份

| 对象 | 身份或复核入口 |
|---|---|
| 生产通用写入器 | `18a9161ee3bc104279f9ed3b6cdd809527bd4675`，src/commit.rs 中的 append 和 src/journal.rs 中的 append_batch_with_sync |
| 移植的第一版 | `ecf3824cbc18f3a7eecc3053d11a977f9d7ea980`。历史 guarded-src.tgz 提供协议原型。此次实际修改包括旧目录路由及失效根保护 |
| 共享零缓冲与短读缓冲 | `1ae8bc40112b34b5e1b04f0cc79d39456501e404` |
| 最终源码 | `b912edae583ab899081b78b3306b6261a7265d2d`，依赖锁 SHA-256 `e42caf5fa903ac9c49d4fa2d46445f8313c9d275be9557dd75208febcbc23e04` |
| 实际 ELF | identity/compact.sha 及 identity/tool-identities.txt。两个容器运行同一份 Linux ELF，两份启动核验均在 identity/ |
| 编译器 | Rust 1.100.0，Edition 2024，release、ThinLTO、一个 codegen unit，系统 glibc。驱动与引擎分别固定依赖锁 |
| 竞品 | 官方 kevy-embedded 7.0.0 的 core、persist 特性。源码入口见 identity/kevysource.txt。服务身份取每台 compact-run.log 的启动哈希，见原始证据包 |
| 故障 | receipts 中 compact-controls、compact-extra 和 compact-pad。extra 的最后三行是带探针的系统调用控制，未进入性能统计 |
| 历史反例 | history 中三方绝对中位数、逐轮数据及超门项目。identity/history-extra.tgz 保留前两版完整或中止时的产品收据。第一版 async_existing 的重新打开意外包含两次打开，仅该重开格作废，写入计时有效。后两版计时只打开一次 |
| 复算 | compact-absolute.csv、compact-pairs.csv、SPACE.md；product 下的 absolute.csv、paired.csv 和逐机 JSONL 支持从原始运行重建全场景表 |
| 平台 | 双 Linux 容器各 8 CPU 配额、16 GiB 限额、AMD EPYC 9K65；共享宿主、overlay、热文件缓存。Windows 的通用持久化库测试两臂出现相同 23 项失败，失败集和日志保留于 environment/。此次新格式限 Linux |
| CI | ci-identity.json，包含被检验 head 及 push、PR 两个工作流链接。源码清单由 tools/source_manifest.py 校验 |

## 重跑

在两个有 Rust 1.100.0、C 编译器、Python、taskset 的 Linux x86_64 空目录，分别运行以下命令。ETL 使用 Python 标准库。构建路径改变可能导致新 ELF 哈希，复现者应保存自己的散列。

```sh
bash /path/to/research/parallel-ack-266/reproduce.sh /path/to/research/parallel-ack-266 gb1
# 第二台主机使用 bfk。将两台输出放到 tables.py 同目录后执行
python3 tables.py compact
python3 gates.py compact
python3 report266.py
cd product && python3 results.py
```

driver-src.tgz 是源代码归档，含 Rust 基准、锁文件、C 观测器、故障注入器、双键事务与填充写入控制，以及真实 TCP 驱动的 Python 调度。用本项目已有的固定服务器及负载生成器，在各自的隔离目录运行 product.sh。该脚本对照原始身份文件验证服务和客户端哈希，然后依次执行 native261.py、tcp261.py、extended.py、open.py、supp.py。服务程序不放入 Git。完整运行使用的实际二进制及两个容器的原始收据另存本地案卷。

主面板每机六轮，三个引擎的顺序遍历全部排列；每轮同种子、同调用数、同 8 个应用分片、同 128 个预填充键（热键一枚）及相同值。每个调用者访问互不重叠的键子集，仍可能竞争同一内存分片。逐笔成功后重开逐字节核验。Sync 目标每轮每臂 2,048 次，Write 每轮 8,192 次并将最终屏障计入吞吐。所列 Write 请求 P99 为 API 调用延迟，最终屏障耗时另列。P99.9 在该样本量下留空。CPU 是进程 CPU 时间，RSS/PSS 在关库前采样。每个绝对列独立取中位数；相对值先在同一容器、同一轮相除，再取中位数。

强同步对照限于双方确实执行的单键覆盖、每次成功返回与恢复后的值。Kevy 的 Always 通过分片 AOF 落盘，Nazo 的通用事务保留旧对象所有权、跨分片原子发布及首错准入。整机掉电、存储虚报同步、所有数据与见证共同回滚、长期维护、冷盘、G3 外部原生资源以及竞品跨分片故障等价仍在资格之外。
