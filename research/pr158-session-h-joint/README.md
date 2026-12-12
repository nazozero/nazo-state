# H 给 A 的普通路径实测与消融

[J2 · 参数、诊断和同 ELF 反事实](j2/README.md) · [J3 · 单变量及慢日志读回成本](j3/README.md) · [J4 · H3 与观测写入及读回](j4/README.md) · [J5 · 单次观测与启用路径](j5/README.md) · [J6 · 原生库](j6/README.md) · [J7 · 按需查询](j7/README.md) · [J8 · 资源计数的并发代价](j8/README.md) · [交接及未通过项](NEXT.md)

**J1 结论**　655 上完整功能组合仍存在实质性回退。各命令六轮都低于 main，单是 PING 就有约 302 ns/条的服务 CPU 差距。由此能排除“只有存储查找变慢”这一解释，不能把 PING 差值从各命令中扣除，亦不能把差额全归给某一个模块。此次 H 实测与 A 的组合验收分开。没有修改被测产品或给出合并资格。

## 测量对象

- 6b95449d493b72690265a5ec23ec0c7dcad1bf8e（base），Git tree 6892a9461443f7a5b9253d6e0a927e259284e4df。
- 3737fc35c8efe0d2ec1b2baa2989c8ba59e11959（composed），Git tree ad1ba607171d26c909f746cb6d6ece449edf5fd8。包含 A 的组合、H2。没有 H3、H4、H5。self 仅为 composed 的第二个符号链接。两份源码在 655 按 Git 导出并核对完整树，未将 655 浅克隆的初始 HEAD 当成被测提交。
- [实际 ELF、Build ID、Cargo.lock、CPU/内存限额及 profile](j1/release.jsonl)，[链接收据](j1/linked.txt)，[时序](j1/utc.txt)。Rust 1.100.0，默认功能，cargo build --locked --release -p nazo-state-server。重链会改变 ELF 身份。用于 TCP 的文件路径以 target-builtin/release/nazo-state-server 结尾。
- 2026-12-12 16:15:04–16:16:04 UTC，单台 655 Linux，loopback，128 分片，服务 168/170/172/174，负载 176–191。与 A 的其他主机或 256 分片不是同一面板。没有并行运行本会话其他编译或测量，无物理核独占承诺。

## 绝对结果

16 个 TCP 连接，RESP2 Memory，每连接一批 16 笔在途。每连接独立 256 个键。64 B 二进制值，交替变值覆盖，混合 80% GET。完整响应逐字节核验，结束后再核验全部键。[客户端](j1/tcp/client.rs)的整批延迟从发送前到读完最后一个响应字节，吞吐计入循环内校验。MGET4 算一个命令，PING 无载荷。各列为 main → 3737 的绝对中位。变化按六轮分别相除再取中位。

|命令|百万命令/s|配对吞吐|服务 CPU ns/条|整批 P99 µs|服务 PSS KiB|
|---|---:|---:|---:|---:|---:|
|GET|13.098 → 5.971|−50.86%|297.59 → 601.82|40.42 → 78.39|3,004 → 10,091.5|
|SET|10.279 → 4.813|−54.24%|338.57 → 720.48|65.19 → 119.85|2,880.5 → 9,824|
|MGET4|6.092 → 3.278|−45.93%|555.14 → 1,070.54|102.66 → 197.61|3,300 → 10,581|
|80/20|11.272 → 5.495|−50.42%|313.05 → 640.50|40.82 → 86.45|3,086.5 → 10,422.5|
|PING|12.986 → 6.123|−51.65%|261.42 → 563.15|68.75 → 108.45|2,975 → 9,985.5|

[完整 90 窗](j1/service.jsonl) · [绝对中位](j1/medians.csv) · [逐对结果](j1/pairs.csv)。原始延迟 ns，CPU 和 cli 为服务和客户端各自进程 CPU ns/命令，内存 KiB，cores 为进程平均所用核数。每两轮按相反顺序，三组次序由固定种子打乱。self/composed 吞吐配对绝对偏移中位 2.74%–7.40%，混合 P99 达 28.09%。无窗口被删除。服务所选 CPU 报告 steal 增量均为零，仍可能有调度干扰。这组可识别大幅回退，不能用于几百分点的晋级。

## 独立成本控制

1. [调用计数](j1/netru.jsonl)只用作归因。两版 64 B P16 GET、SET、MGET4、混合每批各一次 send 和 recv，GET 未见逐命令 glibc 分配。组合约每批一次 getrusage(RUSAGE_THREAD)，main 此处为零。P64 GET 4 KiB 约每 16 条一次，P1 每条一次。调用次数不能代替耗时或真实执行工作。
2. [嵌入式计数](j1/events.jsonl)使用 f0afb579 的 EmbeddedCommands 驱动，32 B、64 键、单连接、每 16 条记录一次延迟。GET/SET 的 command 各 malloc 3 次，realloc 1/2 次；request 各 malloc 2 次。head、carry、ledger 身份见 [H 分支 H3–H5](https://github.com/nazozero/nazo-state/blob/844119b8b0da9f1dd50bc05b2ebe32ba088c3606/research/pr158-session-h-embedded/fourth.md)，辅助列不作同步计时。[CPU 读数控制](j1/rusage.jsonl)表明嵌入式命令几乎逐笔读取一次。events 数组为 malloc、calloc、realloc、free、请求字节数，扩展时再加 send、recv、writev、epoll_wait、getrusage 计数。边界可能包含少量维护调用。
3. [服务](j1/profiles.jsonl)和[嵌入式命令](j1/cmprofiles.jsonl)各自使用实际 ELF 的 SIGPROF 采样。组合 GET 的 5,921 个样本中约 52% 位于该 ELF，其余不强分配给业务函数。该采样能给出热点位置，不是硬件事件、锁等待或独立因果证明。见[额外服务语义控制](j1/wire.jsonl)。

## 复现

```sh
repo=$(git rev-parse --show-toplevel)
d="$repo/research/pr158-session-h-joint"
(cd "$d" && sha256sum -c SHA256SUMS && python3 -B report.py j1 base,composed,self 01236 1)
# 完整本地 Git 对象、新目录、同架构与 affinity。省略最后一项只做无注入服务面板。
bash "$d/replay.sh" "$repo" /tmp/h-joint-clean with-probes
```

重放的 events.jsonl 仅含本组所需的 composed。样本器和计数器为 Linux/glibc 诊断专用，不参与上表计时。H 不覆盖 A 的集成裁决、其他平台、持久化或长期资格。
