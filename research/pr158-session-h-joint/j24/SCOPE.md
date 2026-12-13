# H · J24，访问年龄的取时精度

2026-12-13 UTC。只在 e7113e8e 上改变 Linux 访问年龄的取时源。原生字节表启用访问跟踪后存 24 位整秒和频率。每个命中、修改、原子更新失败重试仍取时。J19 的跨键时间复用和 view 都不带入。TTL、事务期限、命令耗时和用户时钟保持原样。采用已有 nazo-linux-io 与 libc，核心保持禁止 unsafe。候选仅研究，未经合约签收不转为默认。

[Linux 文档](https://docs.kernel.org/core-api/timekeeping.html#coarse-and-fast-ns-access)说明粗时钟反映上一个系统计时更新，更新间隔与部署有关。[VDSO 原理](https://github.com/torvalds/linux/blob/master/lib/vdso/gettimeofday.c)只作机制参考，实测依据本机程序。先在 pu5 对时钟做六轮正反序，2,000,000 次/轮，检查分辨率、每秒边界和逆向。只有出现可辨认 CPU 差距才启动完整产品对照。

主面板固定 16 连接 P16 命中 GET、未命中、SET、MGET4、混合，加 PING、P1 和 4 KiB P64；64 B 嵌入式命令和 request，单、四调用者。沿用随机及逆序六轮，anchor 为同机 e7113e8e，self 使用相同文件。pu5 宿主繁忙，保留所有数据。强信号在命中和 MGET 的 CPU，同一主查询多键时也不得延迟后续键。若有效，再在低干扰 iqu 独立复核。未命中和 PING 是无目标工作的对照。仅局部取时改善不签收。

对照实际 LRU 与 LFU 时刻读回、跨秒长暂停、回绕、TTL、并发延迟读者及失败返回。明确秒边界可能影响 IDLETIME、LFU 衰减与淘汰顺序。不得用模拟时钟脚本代替真实取时验证。若出错后切换时钟可导致 24 位回绕误判，必须单列并解决后才提交生产增量。
