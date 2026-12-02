# 持续热点与集中到期的原生公开 API 验收

使用冻结组合 `63c27c6d0ec4bc9d240355889f85066121b46ede`，官方 Kevy Embedded 7.0.0，固定上游提交 `e756b61f68c90f889757914eed4ebe608e1ea0dd`。锁文件使用发布包，Kevy 启用 core/persist 编译特性，运行 Memory。Nazo 走公开 typed Store 及默认 RandomState。每项都使用 64 shard 和同一 Linux Rust 1.100.0、Edition 2024 release ELF。一臂运行一条独立进程，Nazo 后接 Kevy，保持 guest CPU 4–8。CPU 9 上的外部监控每 15 秒读取 PID、启动 ticks、affinity、CPU 与 RSS。它验证进程连续性。虚拟核心与宿主隔离未知，时段错开，因此仅报告实测顺序对照。

## 固定负载

- 两臂各至少 3,600 s monotonic 计时。每臂预填 208,192 个 16 B 键、64 B 值。每条成功借用读逐字节校验。四个调用者按绝对时刻每 10 ms 各启动一个 640 操作的批次。预定 256,000 读/秒，60 分钟共 921,600,000 读，不跳过滞后批次。此负载用于长程验收。
- 所有调用者共享同一热点。85% 命中 8,192 个到期组候选位置，10% 命中 256 个永久热点，5% 访问其余冷键。两臂相同的访问序列和完整值 oracle。
- 每周期第 45 秒控制同一批键逻辑到期。Nazo 接收绝对 Instant，Kevy 接收在调用前重新取的剩余 Duration，各自使用原生时间检查。外部有界允许窗口只覆盖期限附近及逐键复填期间。批次起止时刻决定稳定窗口的严格命中/缺失检验。首次报告的缺失时间是触发它的批次开始时间，采样步长 10 ms。
- 两臂统一 10 Hz 维护。周期第 45.000、45.100、45.200 秒省略 tick，第 45.250 秒逐键验证整个 cohort 逻辑缺失，维护从 45.300 秒恢复。Nazo 调用 sweep，Kevy 走既有官方 tick 和通知队列排空包装，分别记录检查/采样数与实际回收数。每周期在第 53 秒复填前，必须实测两臂均自然回收 8,192 键，无 DEL。第 53 秒复填原 cohort，每键同内容，第 54.5 秒之前必须完成逐键检查。最后再检查完整键集。
- 循环中每 64 读随机选一个做 API 墙钟计时，独立于键选择。每分钟 240,000 个 aggregate 样本和分角色计数，全程合并 HDR。整个进程 CPU 包括请求生成、校验、维护、复填、内外时钟和控制。读线程、逻辑查询、维护、回填各有独立 CPU 计数。每分钟读取同一进程 RSS/PSS，VmHWM 用内核值。启动、预填、测量、末态 oracle 和退出分别有收据。销毁期 CPU 仅有进程退出收据，未单独计时。
- P95/P99/P99.9 为借用 API 区间，含实际回调读取和锁等待；没有独立锁计时。批次唤醒延后和超时另计。未做最大吞吐或开放队列结论。

## 命令

宿主，从包含固定提交的本地工作树创建 Git archive。容器使用原 WSL2 镜像 `sha256:6f14b2b4b278ec0d50aa1d69541c304ce0f95e0f6268487aa9924af1c2e9aebe` 和 CPU 掩码 4–9。把本目录 build.sh、run.py、sustained.rs、audit.py 与源码 archive 复制到容器 `/work/sustained86`，archive 命名 `source.tar`。

~~~sh
git archive --format=tar --output=source.tar 63c27c6d0ec4bc9d240355889f85066121b46ede

# In the container
cd /work/sustained86
mkdir -p src
sh build.sh
taskset -c 9 python3 run.py
# Other terminal, CPU 9
taskset -c 9 python3 audit.py
# After both arms exit
taskset -c 9 python3 audit.py --complete
~~~

使用空结果目录，避免把未完成或失败的过程替换进原计划。原始输出与独立进程观察记录由审计器校验。最终只需要计划、分钟表、分角色直方图、退出记录和源身份。
