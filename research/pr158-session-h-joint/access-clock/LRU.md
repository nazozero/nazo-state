# H · 延迟读者覆盖较新访问时间

适用 #158 的 `1f146de293fc478e190aad1dd33cf4fe2500e68b`，修订 [3384bffb](https://github.com/nazozero/nazo-state/commit/3384bffb31fb86287ab7ea3c2c0f0439bb8379df)。该提交只改 `src/byte_memory/access.rs` 与其清单。A 如已应用 [LFU 修订](README.md)，可直接取 3384bffb 相对父本的源码增量。合并后仍须按实际树重建清单、检查默认构建。

## 可复现的失败

在 ByteStore 开启 LRU。两个 GET 都持有有效的借用，先读者已取第 59 秒时钟，尚未写回时被挂起。第二位读者取第 60 秒、触碰同一键、成功返回。此时查到空闲 0 秒。释放先读者，仍在第 60 秒查询。两次 GET 都已结束，又没有其他修改，空闲时间应为 0 秒。

- PR 的 load、取时、store 允许最后恢复的读者写入旧秒，结果变成 1 秒。之前的 LFU 单次取时也不改变这条 LRU 路径。31 B 和 4096 B 两种值、普通和跨 24 位回绕各一次，前两版各 4/4 失败。故障输入只控制计时和调度，不改真实锁、GET、访问字或读回逻辑。
- 对同一个访问字使用 `try_update`，如果秒数相同就不写。秒数变化时只在观察到的原字仍匹配时发布，否则重新读字、重新取时。保留低 8 位及原有内存序。四种交错均为 0 秒，包含失败重试的读者各取两次时钟。原 LFU、禁触碰及事务视图控制同时通过。保留 24 位时钟的表示边界，没有覆盖停顿跨完整模周期的 ABA。
- 访问时间影响 IDLETIME 和淘汰。普通报表可以延后构造，这个更新不可放进可丢弃队列。无每次访问的额外分配或新线程。跨秒由普通写入变为条件原子写，重试可能增加成本。这里不授予性能资格。

## 核验

[原始收据](lru-results.txt) 中 pr 为 #158，h 为该 PR 应用 H 五文件增量，corrected 为其上再应用本次修改。只构建根库的交错测试未链接另外四个服务文件。复现脚本从 Git 提取相同的库源码和 [测试时钟](clock_control.rs)，追加 [交错控制](lru.rs)。断言前两次出现指定失败，再要求最后一版六项通过。构建路径不同可改变 ELF 摘要。

```sh
# 在有上述 Git 对象的 Linux 检出执行。参数必须是一个不存在的目录。
python3 -B research/pr158-session-h-joint/access-clock/lru-replay.py "$PWD/../h-lru-replay"
# 对 3384bffb 产品树，不加时钟控制
cargo +1.100.0 fmt --all -- --check
cargo +1.100.0 test --locked -p nazo-state --lib --test byte_memory
cargo +1.100.0 clippy --workspace --all-targets --all-features --locked -- -D warnings
```

sq6 无注入测试中，PR 五文件加修订通过 104+5，H 通过 110+5。H 全工作区全特性 Clippy 通过。额外的单库默认特性 `cargo clippy --locked -p nazo-state --lib -- -D warnings` 在原 H 父本及修订后均失败，五项诊断及位置相同，见收据。不把局部检查等同于完整 CI。
