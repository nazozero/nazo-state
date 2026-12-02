# 同 ELF 四库因果对照

在未改动的 726dd6b3 核心上，同一公开 DurableStore 路径。四个调用者各自对同一固定键集做 1,024 笔 4 KiB 覆盖。单库合计 256 分片，或四库各 64 分片，每调用者固定拥有一个库。1024 个键均写入相同输入，额外每调用者预热 128 笔。26 个进程分别做吞吐、逐笔计时及 syscall 探针。完整值在执行后、重开和 checkpoint 后重开分别验证。

| 指标 | 单库中位数 | 四库中位数 | 逐轮比值中位数 |
|---|---:|---:|---:|
| 覆盖/秒 | 1,619 | 2,542 | 1.603 |
| CPU µs/op | 32.76 | 34.68 | 1.061 |
| RSS MiB | 22.45 | 22.37 | 0.996 |
| PSS MiB | 20.56 | 20.54 | 0.998 |
| P95 ms | 4.004 | 2.562 | 0.616 |
| P99 ms | 5.616 | 3.879 | 0.726 |
| P99.9 | 样本不足 | 样本不足 | — |
| 重开 ms | 18.25 | 20.78 | 1.133 |
| checkpoint ms | 10.69 | 22.22 | 2.325 |
| 含初始化、重开和回收墙钟 ms | 4,219 | 3,282 | 0.768 |

吞吐五个配对为 1.511、1.530、1.603、1.669、1.705。相同工作量下，回收前 WAL 合计 23,299,592/23,299,616 B，四库多出三个 8 B 文件头。checkpoint 后为 4,214,814/4,214,904 B。测得同步次数 0.485/1.000 次/op，平均在途 0.989/3.815，峰值 1/4。在 CNB RTE 上，消除跨库协调可以重现与 Kevy 对照相近的速度提升。四库没有单库原子跨键事务、统一恢复顺序和共享故障合同，结果只用于因果对照。宿主设备真实并行度未验证。

旧驱动对名义 2 s 的最小吞吐分母会截低较快进程。按完整原始记账中实际窗口复算固定工作量，保留该原字段和修正记录。runner 初次启动遗漏了传给既有校验器的 manifest 字段。该启动记录没有进入面板，修复的是采集端，实际 ELF 未改变。最终 26 个进程全通过。[实测与摘要](bridge-summary.json) · [逐轮收据](bridge-rounds.jsonl)

从 `reproduce.sh` 的同一根目录取原源码归档和已有探针，再运行下列命令。无探针的主面板与启用探针的进程分开。

```bash
mkdir bridge
tar -xf nazo-native-sync-726dd6b3.tar -C bridge
cp source/acceptance/closed/main.rs bridge/acceptance/closed/main.rs
python3 bridge-setup.py bridge
rustfmt +1.100.0 --edition 2024 bridge/acceptance/closed/main.rs bridge/acceptance/closed/engines.rs
cargo +1.100.0 build --locked --offline --release --manifest-path bridge/acceptance/Cargo.toml --bin acceptance-closed --target-dir "$PWD/bridge-build"
python3 bridge.py
python3 bridge-report.py bridge-evidence bridge-portable
```

