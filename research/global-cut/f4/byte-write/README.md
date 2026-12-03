# 保留原 WAL 的 Write 字节编码与自然批次合写

最终选定实现、五臂配对、强 Sync、维护、故障结果和使用方法见 [采用决定](VERDICT.md)。下文保留前两次消融。

在 a71b8e24 的临时检出应用 byte-put.patch 可得到公开的显式字节插入；再应用 bounded-batch.patch 得到第二版。源码和默认产品代码隔离。两种入口都使用 Vec<u8> 键值，返回原有旧值，保留原生锁、持久化帧、提交票据、错误检查和原来的时钟读取。显式插入的语义为永久覆盖并清除旧 TTL。第二版将已有自然批次写入同一个最大 8 KiB 的 BufWriter，再在确认前显式 flush。若发生错误，into_parts 防止析构隐式重试。该调整覆盖此试验构建的全部普通 Write；Sync 和 Checkpoint 仍按原方式物理写入。

实测每个阶段 384 个进程，三机、四种工作量、四臂、每机每格四轮，吞吐与逐次时延独立进程。每次写 16,384 个值，最终屏障、现场和跨进程重开时的 4,096 个值都作核验。统计保留最慢轮和配对反转。第一阶段 original 是未改生产 ELF；第二阶段 original 是上阶段显式字节写 ELF，generic 是开启有界合写的普通 Vec 编码，bulk 是连续字节编码加有界合写。两个阶段的 Kevy 均复用同一官方 ELF。两个 Nazo 编码路径始终在同阶段同一 ELF，用打开时选定的函数指针调用。配对以相同容器、数据种子和计时模式匹配。

按块编码的单写者 4 KiB 吞吐为 228,980，普通生产为 156,400，Kevy 为 152,311 ops/s。四调用者 64 B 分别为 386,056、379,069、767,059 ops/s。第二版四调用者 64 B 的绝对吞吐 604,271，对 Kevy 695,601；配对中位 0.779，2/12 胜。单调用者 4 KiB 它达到 260,216，Kevy 为 149,931，12/12 胜。全部 CPU 与延迟见 [第一版](absolute.csv)、[第二版](batch-absolute.csv)、[配对一](pairs.csv)及[配对二](batch-pairs.csv)。

单独系统调用计数（含预填、核验、重开）显示四调用者 64 B 的 20,480 个完整帧，从 40,961 次 WAL write 变成 13,279 次，两个构建各有 2 次 fdatasync。合写后的单次数据长度为 97、194、291、388 B，可直接核实一个系统调用含 1–4 帧。此计数支持小值减少系统写的机制；没有独立分摊 CPU 缓存、调度或锁等待。[计数](trace.jsonl)

分别对两版构建验证空键、0/1/64/127/128/255/4096/65536/65537 字节值、旧值所有权、九帧二进制完全相同、普通 Sync 重开、带期限值覆盖、Checkpoint 及 Write 重开。组合补丁另以真实 write 返回 7 个字节后继续成功，或再报 ENOSPC/EIO。两次终结失败都拒绝后续写和屏障，重开后仅保留原值并移除未完成的七字节尾部。未覆盖实际掉电和所有负载下的非回归，保留为研究候选。

重建及回放，需要 Linux、完整 Git 仓库和 Rust 1.100.0。

```sh
sh build.sh /path/to/nazo-state /tmp/nazo-byte-build
sh fault.sh /tmp/nazo-byte-build
python3 reduce.py
python3 reduce.py batch
```

从 ../bench/rebuild.sh 重建 prodwrite 与 aof_fence，设置 F4_REFERENCE 指向二者所在目录。复制 codec、batch、panel.py、batch-panel.py 到各评分机的新目录，各执行 python3 panel.py HOST 与 python3 batch-panel.py HOST，HOST 分别为 0js、78t、bad。设置 BYTE_PUT 的工作在驱动内完成。压缩包保留两次测量的全部逐轮数据。重建 ELF 如含不同编译路径，摘要会变化；实测身份见 [第一版](codec.build.json)、[第二版](batch.build.json)。同一执行者开发并复核；此处没有人员独立签署。
