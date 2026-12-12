# H · 一个访问字的一次时间

[产品增量 e139d8c6](https://github.com/nazozero/nazo-state/commit/e139d8c6e11e540a720f1a89882ae04912ccb07d) 只改 `src/byte_memory/access.rs` 与源码清单。PR `1f146de293fc478e190aad1dd33cf4fe2500e68b` 对应文件与该提交父本完全相同。A 可在 PR 上单取此文件，再更新其实际组合的清单。[原始控制和哈希](results.txt)。

## 为什么要同步更新

LFU 的频次与最近访问秒数共同决定后续衰减和淘汰。原实现先取得写回秒数，再进原子更新重新取秒数计算衰减。重试时也会沿用先前的写回时间。把记录整体延后会改变下一次访问看到的状态。本次只在每次实际尝试更新时读取一次当前秒，同时用于衰减与写回。竞争导致 CAS 重试时，依据新读到的访问字重新取时。随机选择仍每次访问一次。表内及事务暂存视图查询也只取一次时钟。保持 24 位回绕、衰减为零时不衰减、频次饱和、访问元数据宽度和 TTL 时钟。没有跨键、跨命令复用，也没有添加线程、队列或持久化格式。

## 固定时钟反例

置初始频次 5，初始秒 0，衰减周期 1 分钟，增长因子 0。第一个 GET 若在第 59 秒发生，频次变为 6，第 119 秒再 GET 应先减一再加一，仍为 6。若第一个 GET 在第 60 秒，则先减一再加一得 5，第 119 秒只过了 59 秒，再加一也是 6。原实现跨秒时取第 60 秒的衰减，写第 59 秒的时间戳，导致重复衰减。

| 检查 | PR | 取时一致后 |
|---|---:|---:|
| 首次 GET 只见 59 或只见 60，第二次在 119，频次 | 6 | 6 |
| 首次 GET 跨 59/60，第二次在 119，频次 | **5** | 6 |
| 两个读者交错，第 119 秒观测的空闲秒、频次 | **60，5** | 59，6 |
| 跨界检查空闲秒与频次，实表和事务暂存视图 | **59，4** | 59，5 |
| LFU 64 次 GET 的访问时钟调用数，无并发 | 128 | 64 |
| 默认服务 LRU 64 次 GET 的访问时钟调用数 | 64 | 64 |
| 禁用、LRM 读、NO-TOUCH 的访问时钟调用数 | 0 | 0 |
| 单次启用元数据的 key_memory 检查 | 2 | 1 |

两个读者控制让第一位读者取到 59 时挂起，第二位在 60 完成，第一位恢复后时钟为 60。允许两种串行顺序，最后一次访问必须为 60，频次可以是 6 或 7。实表和暂存视图的跨界查询则允许 (59,5) 或 (60,4)。首组实验包含 31 B 和 4 KiB 值、正常与 24 位回绕，所有方向均保留。这里的时钟专指访问记录用的 seconds()。没有把服务 TTL 或整个进程的时间调用算进去。

## 复现

```sh
export RUSTUP_TOOLCHAIN=1.100.0
python3 research/pr158-session-h-joint/access-clock/replay.py /tmp/h-access-new
cargo fmt --all -- --check
cargo test --locked -p nazo-state --lib
cargo test --locked -p nazo-state --no-default-features --lib -- byte_memory::
cargo test --locked -p nazo-state-server --lib -- memory_expiration_and_ttl_reads_preserve_frequency
```

脚本从同一个 PR Git 树构建两个使用固定访问时钟的副本，验证原文件身份后只替换 access.rs。使用不同目标目录。Windows x86_64 实测原版 1 项通过、4 项触发预期反例，修复版 5 项通过。后四条命令使用 H 产品树，无测试时钟，格式通过，110、52、1 项分别通过。Windows `cargo clippy --locked -p nazo-state --all-features --lib --tests --no-deps -- -D warnings` 在本增量前后均报告相同三项未使用代码。655 于本次控制前关闭。未取得 Linux 默认 release 性能资格。禁止从函数调用数或 LFU 策略推算默认 TCP 收益。
