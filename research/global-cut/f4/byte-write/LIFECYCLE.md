# 选定源码的普通读取、结构体移出和异构业务控制

同一台容器、四个调用者、八个分片、相同键和日程。新编译的 panel 同时包含选定 Nazo 源码和官方 Kevy 7。基线臂使用先前已冻结的生产 panel。三机各三对，另开逐次计时进程，共 162 个进程。每个进程核对完成量、最终键域及业务结果。

| 内存负载 | 生产基线 ops/s | 候选 ops/s | Kevy ops/s | 候选相对生产配对中位 | 候选对 Kevy 胜数 |
|---|---:|---:|---:|---:|---:|
| 4,096 键，4 KiB，普通命中读取 | 51,561,576 | 55,919,580 | 61,960,917 | 1.001 | 0/9 |
| 65,536 个原生 Record，逐个 take 并消费及析构 | 3,643,467 | 3,678,345 | 9,801,986 | 0.998 | 0/9 |
| 4,096 键，七类业务值，80% 读 | 36,318,743 | 36,831,220 | 6,759,924 | 0.997 | 9/9 |

绝对中位数分别取自各臂全部轮次，不能把两列绝对中位数相除当作逐轮中位数。结构体移出按每进程 65,536 笔计数，原驱动的 P99.9 低样本保护仍然有效，表内留空。Record 持有 String、Vec<String> 和 BTreeMap。Nazo 使用原生对象，Kevy 客户端适配按 Postcard 重建对象再读相同字段并按正常路径析构。因此异构混合读有表示与适配成本，不能推导字节查表速度。此次写候选没有改变生产的 Memory 表及生命周期机制。上述有限对照仍未取得完整非回归或全面吞吐领先资格。

复现使用 ../bench/drivers/harness 和它的 Cargo.lock，指向 candidate.sh 生成的精确源码作为相邻 prod 目录。用 cargo build --release --locked --bin panel 生成 selected-memory，将旧生产 memory-panel 和 lifecycle.py 放入同一目录，逐机执行 python3 lifecycle.py HOST。固定 ELF 与选定库构建输入见 [身份](memory-identity.txt)。运行 python3 lifecycle-reduce.py 从 lifecycle-rounds.zip 重算[统计表](lifecycle-table.csv)。
