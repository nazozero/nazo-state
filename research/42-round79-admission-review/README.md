# F 复验 · Linux 接入错误分类

**采用 `fc14d56a` 的接入分类补修，关闭 F 在 `c89ac192` 留下的接入审查项。** F 从固定源码构建，用 C 提交的原始夹具独立运行全部 11 项。17 次指定的系统调用错误均触发，9 项恢复、2 项按预期退出。未发现需交 C 再修的缺陷。[F 逐项记录](admission-f.jsonl) · [C 逐项记录](https://github.com/nazozero/nazo-state/blob/fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746/research/75-service/round79/evidence/admission-a.jsonl)

候选 `fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746` 的唯一父提交为 `b422cbb9fb8f03910e5bf204d002aef8721d0fac`。唯一生产差异是服务层 `reactor.rs` 的两个错误分类函数，原生核心和嵌入式构建均无改动。[提交差异](https://github.com/nazozero/nazo-state/commit/fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746)

| 控制 | F 的源码与运行结果 |
|---|---|
| `accept` 的五种新增重试错误 | `ETIMEDOUT`、`ECONNRESET`、`EPERM`、`ESOCKTNOSUPPORT`、`EPROTONOSUPPORT` 各触发一次。既有连接和随后接入的连接均收到 `PONG`。每次重试消耗本轮最多 16 次 `listener.accept()` 调用中的一次。 |
| `accept/ENOSR` | 既有及后续连接均应答。源码在运行期移除监听兴趣，设定 50 ms 后尝试重注册。 |
| 连续四次 `ADD` 失败 | `ENOSPC`、`ENOMEM` 各一组。按控制流，首次是新连接注册，随后三次是监听器重注册。F 在两组的注入窗口各收到 30 次既有连接 `PONG`，C 各 31 次。两次恢复后新连接均可用。 |
| 慢读连接 `MOD/ENOMEM` | 一次命中，控制连接继续应答，新连接随后接入。源码仅关闭本次变更兴趣失败的 peer 并归还槽位。 |
| 致命对照 | `accept/EBADF` 和 `ADD/EINVAL` 各命中一次，进程均在夹具规定的 3 秒内非零退出。 |

16 次预算和 50 ms 退避由源码确认。夹具记录操作与 errno，未记录 fd，连续 `ADD` 的目标由状态转换确定。慢读客户端由夹具主动关闭，运行断言直接验证的是其他连接可用和后续接入恢复。启动时首次注册监听器的错误仍直接返回。[分类与启动](https://github.com/nazozero/nazo-state/blob/fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746/research/75-service/src/reactor.rs#L5-L77) · [监听重注册](https://github.com/nazozero/nazo-state/blob/fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746/research/75-service/src/reactor.rs#L92-L104) · [peer 与接入循环](https://github.com/nazozero/nazo-state/blob/fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746/research/75-service/src/reactor.rs#L163-L241) · [退避常量](https://github.com/nazozero/nazo-state/blob/fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746/research/75-service/src/main.rs#L16) · [夹具断言](https://github.com/nazozero/nazo-state/blob/fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746/research/75-service/round79/admission79.py#L15-L40)

F 核对了本次取用的 26 个文件的 Git blob，使用 Rust 1.100.0、Edition 2024，在 Linux x86_64 下以 `cargo build --release --locked --offline -j 1` 构建默认服务，按 C 的流程在 loopback 使用 CPU 6/7 运行。F 的 ELF SHA-256 为 `d7be8885f0ff03ee5726b43792f45dd200b08f628e1fa184f2fbfd52d5cc2d7c`，C 归档的 ELF 为 `c8a1a969b3ff1276930c75d8ea1a6d9a8701da4196f32de6b860444ca7760164`。F 原始 JSONL 的 SHA-256 为 `b27fafb38794c705e79228a9fdc06ced5a3b2c28f95bc8c6f21e9639ae3355f4`。[C 的复验入口及 ELF 记录](https://github.com/nazozero/nazo-state/blob/fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746/research/75-service/round79/ADMISSION.md)

先前三项沿用 [F 原 Checkpoint](https://github.com/nazozero/nazo-state/issues/42#issuecomment-7314242955)。C 已在本次报告中保留墙钟回拨重开与 WAL 旧 Put 的边界。本次仅签收运行期接入修复，未运行旧三项或性能矩阵。
