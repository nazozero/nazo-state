# 墙钟回退的原生与服务实测

使用冻结库的公共 FixedClock 与 DurableStore<Vec<u8>, Vec<u8>> 写入一条带期限的记录。到期后确认逻辑缺失，显式 sweep 确认 removed=1、resident_len=0，再正常退出。比较保留原始 WAL 与 sweep 后已完成 checkpoint 两种状态。在新进程正常重开及将其 CLOCK_REALTIME 向后移动一小时的情况下，分别用原生 API、冻结服务的 TCP GET 与 PTTL 读同一个目录。子进程之外的时钟没有改变，CLOCK_MONOTONIC 继续使用系统真实值。

| Sweep 后的 WAL | 新进程墙钟 | 原生打开 | 实际 TCP 回复 |
|---|---|---|---|
| 仍有旧 Put | 普通 | 缺失、驻留 0 | GET nil，PTTL -2 |
| 仍有旧 Put | 后退一小时 | 原值 v、驻留 1 | GET v，PTTL 3,599,903 ms |
| 成功 checkpoint | 普通或后退一小时 | 均缺失、驻留 0 | 均 GET nil，PTTL -2 |

每次只读重开前后 WAL SHA-256 相同。当前文档明确允许该行为；要求过期不可再现的部署需要额外的墙钟条件、持久化删除或完成 checkpoint 的保证。模拟偏移量给出的是进程重新采样墙钟的结果，没有量测真实 NTP 或宿主校时分布。[四组原始收据](results.json)

从冻结候选先执行 cargo +1.100.0 build --release --workspace --locked，调用 bash build.sh TARGET_DIR OUT，再执行 python3 check.py OUT/probe OUT/realtime.so TARGET_DIR/release/nazo-state-server PRIVATE_EXT4_PARENT。build.sh 按这次 Rust 1.100.0 Cargo 产物布局收集 -L dependency，纯审计代码单独链接，不进入生产 crate。
