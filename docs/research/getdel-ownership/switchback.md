# 四调用者同一 ELF 交替实验

原版 B 和提前返回版 D 编入一个诊断 ELF。两种方法使用同一个默认安全哈希 Store、同一张表和同四个常驻调用线程，全部成功返回原生 Vec。每期由一个辅助线程按相同顺序预载 524,288 个 64 B 值并读取前 8,192 个键。每个调用者负责固定连续区间，计时从起跑屏障开始。调用者检查 #71 的长度、16 字节键前缀、版本字节和末字节，在当前调用内释放 Vec。辅助线程每期结束后通过公开读取核验所有键缺失。整期 CPU 采用四个调用线程 CPU 时间之和。每一对内相同采样偏移，时钟包含校验与释放。[驱动](switchback.rs)

每种计时方式使用两个独立进程，各六对。一个进程从 B 开始，另一个从 D 开始，之后逐对交替先后次序。每个进程都有独立的安全哈希随机种子，复用该进程中的 Store 固定了分片映射。顺序预载会重用表空间，分配器状态和各桶的物理地址可以随期改变。两种实现使用四份在编译期展开的循环，B/D 选择位于整段循环外。该 ELF 的 B/D 移除符号长 702/681 B，与正式 #71 驱动相同。

| D/B | 12 对中位 | 范围 | D 更优 | 两进程各自中位 |
|---|---:|---:|---:|---:|
| 无逐笔时钟吞吐 | 1.034 | 0.664–6.966 | 8/12 | 1.060 / 0.951 |
| 无逐笔时钟 worker CPU/op | 0.995 | 0.320–1.486 | 6/12 | 0.968 / 1.089 |
| 计时 P95 | 1.020 | 0.606–1.719 | 4/12 | 1.020 / 1.011 |
| 计时 P99 | 1.017 | 0.608–1.692 | 4/12 | 1.017 / 1.016 |
| 计时 P99.9 | 0.846 | 0.104–10.929 | 8/12 | 0.730 / 1.058 |

无逐笔时钟的单个 B 期曾耗时 509.1 ms，对应 D 为 73.1 ms。该对保留在范围与中位数中。每个计时期采 131,072 笔。完整结果覆盖 48 期，未剔除首对或异常值。这组控制支持重复的实际指令消除，无法确立稳定的完整 GETDEL CPU 或尾延迟收益。[逐期数据](switchback.csv) · [复算](switchback-summary.py)

Rust 1.100.0、Linux x86-64 和 GNU 工具下可从当前证据提交重建。运行时需在相应系统中选用四个独立调用核及一个辅助核。以下命令使用本次 guest 的核号，与正式测量共用文件锁。源码块从公开的 #71 评论提取并按已公布 SHA-256 核验。

```sh
e=docs/research/getdel-ownership
bash "$e/build.sh" /tmp/getdel-rebuild
cd /tmp/getdel-rebuild
for cell in '0 B' '4 D' '4 B' '0 D'; do
    read -r stride first <<< "$cell"
    flock /tmp/nazo-state-round5-timing.lock ./switchback "$stride" "$first" 6 0 1,2,3,4 > "$stride-$first.csv"
done
```

上段循环在 Bash 中执行。复算本次收据可在仓库根目录运行 `python3 docs/research/getdel-ownership/switchback-summary.py docs/research/getdel-ownership/switchback.csv`。[构建与版本](build-identity.json)
