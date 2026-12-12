# 655 定向消融与反例

[H3/H4 主面板](../third.md)与这里的筛选分开。筛选有些在 168 起的固定核组计时、在 24–63 进行独立构建，不能赋予生产资格。union 是单独用完整服务的库特性构建的核心，见 quick.sh。path、owner、usage 和 live 另链专用驱动。正式面板用实际默认构建，不沿用筛选的速度。所有控制都只在独立副本实施。

[raw.csv](raw.csv) 保存原始 5,270 行，series 为文件名主干，seq 为该文件中原行号。batch64 展开为 b50_ns、b95_ns、b99_ns、b999_ns，events 展开为 malloc、calloc、realloc、free、bytes。导出后逐字段回读核对。同格同轮按 arm 配对。小列表 r=6 是分配计数，不计入 0–5 的性能。每个 *-id.jsonl 及相关身份收据给出实测源码、链接物或哈希。辅助文件可用 [variants.py](variants.py) 重建，见 [对原始源码的逐字节比对](variants.txt)。其摘要覆盖 src 所有文件与 memory_controls.rs，按正斜杠相对路径及原字节顺序计算。

|组|实际控制和裁决|
|---|---|
|smallpatch|队列每命令约 1.5 次分配降至 1 次。8、8192 元素吞吐分别约 −5.87%、−4.97%，不采用。|
|rows|预留容量的行缩小记账范围。单调用者 64 B 有利，四调用者 64 B −2.61%，4 KiB −4.46%。|
|oneguard / front|消除第二次加锁，LRU 提升 17.67% / 12.67%，但关闭记录的普通 SET 单/四调用都受损。hint 的注入次数为 45，原版 40，不采用。admit 将能力检查放在原写保护内，按调用类型静态区分，LRU +12.85%，关闭记录 +1.62%。H3 对应 relay，最终资格另测。|
|owner-probe|同一 H2 ELF、无索引或订阅的普通字节。仅对这一子集比较 validate + take 与完整 Native GETDEL，末端同样校验、析构、重插。16 KiB 有潜力，四调用者 64 B 反例约 −5.46%。不能把绕过 Search 的诊断移作产品。|
|handover / handover2 / take-inline / isolate / prefix / precopy|比较所有权交接与内联边界。强制不内联缩小了观测的函数体，没给出稳定全操作收益。charge、own 的局部计费方案仍有四调用者 81 B、32 B 约 −5.6%、−5.51% 的反例。combo 与 owned 只作筛选，最终评估用 carry。|
|lanes / scan / ticket|原 H4、加互斥的 group、无协调的 spread、完整读取直接封闭的 scan、首次采样受干扰才重取的 ticket。每项 20 格 × 3 臂 × 6 轮。group 单调用者变长写 −15.3%，四调用者 32 B 移出 −10.9%。scan 和 ticket 的正式继承关系需结合独立性能面板判断。|

[计数并发控制](usage_live.rs) 每轮单写者 1,048,576 次先增后删，跨 256 个键，正确的每个观测值分别只能为 1/2 个键、40/80 字节。meter-live 里不做协调的 spread 在 301,880,470 次采样中实际返回了 111 次非法键数和 155 次非法 payload。原有十项静态及并发用量测试均未抓到这一反例。ticket-live 的同一组配对中，连续一个观察者时 carry/scan/ticket 写者 4.87/2.78/4.50 百万次/秒。ticket 在 24,376,360 次采样中没有非法值，但完整查询从约 0.8 ns 增到约 25 ns。普通内存上限只需要 allocated。各臂实际 ELF 另见 [measurement-checks](measurement-checks.txt)。

[有限模型](observe_model.py) 按顺序一致原子事件穷举两个计数分组、三个写操作和两个序列化读者。用独立位代替每笔变化，检查完成先后依赖、开始前完成的前缀和两次读取的包含关系。直接求和、第二次观察不等待这两个负对照均找到反例。见 [结果](observer-proof.txt)。这是单个字段、有限交错的验证，不证明无饥饿或多字段同一时间点快照。

[ex-check.txt](ex-check.txt) 中 exact-check-all/none 错用了上一次测试产物，只跑出 3 项，结果无效。重新使用隔离目标目录，各 5 项，实测产品均独立构建。正式注入也要检查 Compiling 的路径，见 [H3/H4](../third/counts-proof.txt)。

## 重建方法

在包含 [replay.sh](../replay.sh) 驱动的独立 Linux 目录中，使用 Rust 1.100.0。先导出 H1 的 src 再运行生成器，不在工作状态上覆盖。示例只重建控制，不会推送。

```sh
repo=$(git rev-parse --show-toplevel)
tools="$repo/research/pr158-session-h-embedded"
# 令当前目录为 H 的新实验目录，已放置上级目录中的驱动及 link.sh、alink.sh。
git clone --local --no-checkout "$repo" ticket
git -C ticket checkout -q --detach bdcbc269
(cd ticket && python3 -B "$tools/probes/variants.py" ticket)
bash "$tools/probes/quick.sh" ticket
# 用同样流程构造 carry、scan，各自保留 target-union
H_CORE=168 PYTHONPATH=. python3 -B "$tools/probes/probe3.py" extent carry,scan,ticket 6
python3 -B "$tools/probes/observe_model.py"
```

目录名、链接条件和仓库元信息会影响 ELF。新构建必须自行留存 SHA-256、Build ID、工具链及实际工作量。
