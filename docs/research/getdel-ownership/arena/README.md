# glibc arena 对分配来源与回收成本的影响

使用 glibc 2.41、原版 af3 和同一 origin-stock ELF。一个进程使用 glibc 默认设置，另一个设置 `GLIBC_TUNABLES=glibc.malloc.arena_max=1`。两侧均加载只在进程结束时调用 `malloc_info` 的同一探针。64 个进程全部通过 524,288 键验证。默认侧 32 个进程报告 5 个 heap，限制侧 32 个均报告 1 个。同一格做四对，测量次序各半。各进程分片哈希独立随机化。[探针](count.c) · [运行器](run.py) · [逐轮收据](rows.csv)

所有插入由同一辅助线程按相同顺序完成。central 的值均由该线程分配。rotate 使用四个工作线程分配，随后由各自的下一个线程负责的区间消费（下标依固定轮换）。立即释放组在返回校验完成时释放 Vec。hold 组保留所有返回值至全体调用结束，采集内存后再顺序回收。表中的 CPU 和吞吐均含回收成本，使用无逐笔时钟轮。每值释放时钟从 GETDEL 入口延伸到该返回值的析构，包括阶段间的内存采样屏障。

| 负载 | 单 arena / 默认吞吐 | 单 arena / 默认 worker CPU/op | 单 arena / 默认进程 CPU/op | 单 arena / 默认清理 CPU/op | 默认 / 单 arena 保留 ΔPSS MiB | 默认 / 单 arena 每值释放 P99.9 |
|---|---:|---:|---:|---:|---:|---:|
| central 立即释放 | 1.102 | 0.979 | 0.962 | 调用内释放 | 0.068 / 0.062 | 2.114 / 2.264 µs |
| central 保留 | 0.942 | 1.035 | 1.035 | 1.101 | 12.070 / 12.062 | 47.202 / 46.137 ms |
| rotate 立即释放 | 0.810 | 1.192 | 1.191 | 调用内释放 | 0.062 / 0.062 | 2.404 / 1.903 µs |
| rotate 保留 | 0.710 | 1.492 | 1.488 | 6.579 | 12.068 / 12.062 | 50.676 / 43.926 ms |

比值逐对相除后取中位，后两列为各侧中位。在 rotate 保留组，将 arena 限制为一个后，清理阶段的 worker CPU 为原来的 6.49–9.74 倍，四轮均上升，完整 CPU/op 和吞吐也均退化。默认设置下 central 对 rotate 的清理 CPU 比为 4.271，单 arena 下为 0.727。这确认 glibc 的 arena 配置能改变多线程分配和释放的成本，以及不同缓冲区来源的相对次序。P99.9 对运行环境高度敏感，四对不足以建立稳定尾延迟排序。测量未拆分 allocator 内部同步、页布局及缓存的独立贡献，本实验也未估计这些因素占历史跨引擎差额的比例。

通过上级目录的 `build.sh`、`build-reclaim.sh` 和 `build-origin.sh` 按顺序生成 origin-stock。四个调用线程绑 guest 核 1–4，协调线程绑核 0。无其他自定义 malloc 调优和预加载库。运行以下命令可重新采样及复算。

```sh
python3 arena/run.py /tmp/getdel-rebuild/origin-stock /tmp/getdel-arena-rows.csv
python3 arena/summarize.py arena/rows.csv
```
