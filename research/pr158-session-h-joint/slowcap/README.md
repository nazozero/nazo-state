# H · 慢日志的命令成本、容量与发布顺序

适用 #158 `1f146de293fc478e190aad1dd33cf4fe2500e68b`。对照取该树，只依次应用 H 的两个 diagnostics.rs 差异。两项可以分别审查。保留 A 的准入、时钟、持久化、监控及最终集成决策。

- [bff10726](https://github.com/nazozero/nazo-state/commit/bff10726805c2f02301d7baaac30e292d905043c) 修正已进入慢日志准备阶段的 SET 越过 CONFIG 清零后又插回一条记录。用同一把队列锁串行化容量设置、截断及插入时的上限检查。原先复制整份选项，现在仅取参数个数和长度上限。满时先移出尾项，释放锁后在本命令内析构。参数脱敏、计数与错误处理保持原义。
- [a27a8ce1](https://github.com/nazozero/nazo-state/commit/a27a8ce188d47aff606ff131118cf974ee7b823b) 将命令标志查询放到阈值、时长和容量判断之后。没有调低采样率。未达到阈值的请求无需再取一遍命令目录。初次创建统计表及其他消费者仍可读取目录。

## 三臂结果

| 检查 | #158 | 仅容量修复 | 再加条件调序 |
|---|---:|---:|---:|
| CONFIG 清零已返回时的 LEN | 0 | 0 | 0 |
| 放行先前已准备参数的 SET 后的 LEN | **1** | 0 | 0 |
| 连续记录 256 条，保留 128 条时的槽位数 | 256 | 128 | 128 |
| 10,000 µs 下每 64 条 SET / GET / MGET 调用 names() 次数 | 64 / 64 / 64 | 64 / 64 / 64 | 0 / 0 / 0 |
| 禁用记录时的同项计数 | 64 / 64 / 64 | 64 / 64 / 64 | 0 / 0 / 0 |
| 记录全部命令时的同项计数 | 64 / 64 / 64 | 64 / 64 / 64 | 64 / 64 / 64 |

SET 均返回 OK，后续 GET 均为 value。三臂保留最新 ID 255 到 128。该构建每槽 112 B，省去 14 KiB 队列预留，不能推算分配器实际占用或进程 PSS。缩容不强制返还旧容量。初版控制漏计 RESET 自身，误期望 192。改为解析 SLOWLOG GET，三臂均核实 SET、GET、MGET 各 64 及 RESET 一条。10,000 µs 是本次行为观测，任一超时命令仍应记录。

`slow_hold.rs` 只在测试副本插入可控暂停及线程本地计数。绝不用于计时。固定在 SET 已捕获参数且尚未取客户端身份处，另一条 EmbeddedCommands 连接完成 CONFIG SET 和 LEN 后才允许发布。该交错仍可能出现在没有队列的原实现。将整份日志直接延后也需要同样的发布约束，并且还要处理 RESET、参数生命周期和背压。此处没有新增队列、线程或延后必要的工作。

## 复现与界限

先取得上述三个 Git 对象。运行以下命令，输出目录必须不存在。脚本在独立目录构建测试程序，默认 PR 只有指定交错一项预期失败。可用 `--prepare-only` 单独生成样本。

```sh
export RUSTUP_TOOLCHAIN=1.100.0
python3 research/pr158-session-h-joint/slowcap/replay.py /tmp/h-slow-observer
cargo fmt --all -- --check
cargo test --locked -p nazo-state-server --lib --test tcp -- diagnostics:: --test-threads=1
cargo test --locked -p nazo-state-server --lib --test tcp --no-default-features -- diagnostics:: --test-threads=1
```

[原始断言、定向测试和身份](results.txt)。Windows x86_64 测试构建，未用跨源码共享生成目录的首轮编译失败作证据。重建后原版和修复版使用独立目标目录，修复版两臂依次编译。重放脚本为三臂各建一个目录。重放准备的三组诊断源码、计数钩子、夹具和 Cargo.lock 共 12 项哈希与实测一致。最后三条命令针对 H 的实际产品树，不含测试钩子。两项提交分别通过格式、默认 1 个单元和 2 个 TCP 控制、精简配置 1 个单元和 1 个 TCP 控制。Windows 全特性 Clippy `--lib --tests --no-deps -- -D warnings` 的 3 项报错与改动前相同，见收据。

655 已关闭，本组无 Linux 默认发布实测。函数进入次数不能推导机器指令、吞吐或尾延迟。与 [J7](../j7/README.md) 的实测版本分列。
