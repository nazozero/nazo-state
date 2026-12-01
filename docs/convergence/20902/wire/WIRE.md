# F 20902 组合候选的 Memory TCP 配对

本面板直接比较基线 `ce9613752e4dcde5eaca050302e612e53300a7e2` 与 #81 生产候选 `89df60b57653f0ac139e5770e752e524cf85a49d`。普通 GET 的 P95 与 P99 配对中位分别为 1.15912 和 1.11253，触发 `acceptance/criteria.json` 的 1.10 工程复核线。每个指标各有 4/6 对不利，两指标的完整范围分别为 0.884–1.439 与 0.851–1.362。面板不能给出总体无回退结论。变值 SET 的七项主指标均在门线内，但其 P95 第六对达到 3.564；逐轮值见 `network-ratios.csv`。

| 候选 / 基线配对中位 | GET 64 B | 变值 SET 64 B |
| --- | ---: | ---: |
| 实际完成吞吐 | 1.08440 | 1.21004 |
| 客户端与服务合计 CPU ns/条 | 0.95386 | 0.82771 |
| 同一采样时点两进程合计峰值 RSS | 1.00110 | 1.00198 |
| 同一采样时点两进程合计峰值 PSS | 1.00103 | 1.00232 |
| P95 | 1.15912 | 0.92793 |
| P99 | 1.11253 | 0.94076 |
| P99.9 | 1.07783 | 0.97993 |

## 配对与口径

每项使用一个闭环客户端连接、单条 RESP2 命令、64 字节值、8,192 个键、默认 Memory 服务与继承的来宾 CPU 7,8。每个测量启动新的客户端和独立服务子进程。每进程预热 4,096 次，正式完成 114,688 次。每个 workload 与每种观察方式各六对，以相同种子匹配，基线先 / 候选先各三对。单对两臂共持有相同的协作计时锁。执行前的计划与真实命令存于 `plan.json`；SHA-256 为 `73d210e3c788bf3e5bbb5c77be77fb7d985a67b64d55e9a7debbf95b86de389e`。

吞吐、CPU 和内存来自未逐次计时的 throughput 进程。延迟来自单独的 latency 进程，每条从客户端发起至收到回复，读写角色均保留 HDR 原桶。每个进入 P99.9 的单进程有 114,688 个样本，共 24 个 latency 进程。峰值内存为同一时点的客户端与服务进程 RSS/PSS 之和的采样最大值；客户端 CPU 使用进程 CPU 时钟，服务使用 Linux /proc 进程计数，CLK_TCK 为 100。对同一轮先算候选除以基线，再取六个比值中位。每臂自身的中位、六个配对比值及其范围和不利方向次数均包含在 CSV 中。每个条目的吞吐高为有利，其他主指标低为有利。

每个进程校验响应类型，GET 核对该键数据指纹，SET 核对 OK。计时结束后对全部 8,192 个键逐字节核对最终值及期望版本。48 个客户端均零错误、等量结束。独立审计还核对每对 checksum、最终改值键数、进程及命令身份和直方图样本数。共同观察程序是从 `ce961375` 的 acceptance 内独立构建的；仅复用 #79 `bbdb8121e89a28ead95422bfda134c0030f6f1a7` 既有客户端补丁及原桶校验程序。两臂运行的服务进程分别与真实源码哈希绑定。

| 项 | SHA-256 |
| --- | --- |
| 基线服务 ELF | `0fbfb64d49ff960214e28e863bb10d13472a161302a5a0a44e726d2b0b53f675` |
| 组合服务 ELF | `91d6c0980d6ad67f7063c6ffd819224d79ff2be510fe42bb880fee899e01f61c` |
| 两臂共用观察客户端 ELF | `6123d6f72133ed468be447e2542cc184b0c91e1bc6569e1fdda128d1539f2e02` |
| 两臂生产 Cargo.lock | `9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02` |

客体的逻辑 CPU 允许列表相同。物理独占、物理拓扑和祖先资源配额未验证。GET 吞吐单对范围为 0.389–1.843，SET 为 0.342–2.659。以上数据供组合候选复核，未定位源代码原因，亦不涵盖开放环、流水线或跨主机负载。

### 固定工作量时间窗

上游 observer 报告的 elapsed_seconds 在单 worker、零 maintenance 时为 max(配置秒数 1.0, worker 实际经过秒数)。原始吞吐使用操作数除以上述带下限的时长。正式吞吐对全部进程统一使用 114,688 除以唯一 worker 从启动至完成的实测秒数。`network-processes.csv` 逐进程保留这两个时长、两种吞吐、以及按 CPU 取样墙钟时间窗计算的第三种吞吐。下限影响如下四个进程。

| 进程 | worker 秒数 | 实际条/秒 | 原始条/秒 |
| --- | ---: | ---: | ---: |
| get64-1-throughput-baseline | 0.847540163 | 135319 | 114688 |
| set64-2-latency-candidate | 0.957425685 | 119788 | 114688 |
| set64-5-throughput-baseline | 0.973038639 | 117866 | 114688 |
| set64-6-latency-baseline | 0.885754767 | 129481 | 114688 |

修正使 GET 首对吞吐从 0.459 变为 0.389、SET 第五对从 0.352 变为 0.342。两个工作负载的吞吐配对中位与门线结论均保持原值。使用独立 CPU 墙钟窗口复核的配对中位为 GET 1.08429、SET 1.20998。

## 离线核验与复现

`wire-raw.tar.xz` 内有完整的原始 stdout/HDR、stderr 与 rounds.jsonl。该包 SHA-256 为 `da0bafe060af4a44319a80526b41d2e91ace7a372ebada533d5432a73e28afb7`。使用 Python 3.11+ 和 GNU tar/xz。以本目录为当前目录运行以下命令，重新生成两份 CSV 并与固定结果逐字节比较。

```sh
actual=$(mktemp -d)
tar -xJf wire-raw.tar.xz -C "$actual"
cp plan.json "$actual/"
python3 audit_wire.py "$actual" --verify-dir verify --stock stock
cmp network-processes.csv "$actual/network-processes.csv"
cmp network-ratios.csv "$actual/network-ratios.csv"
```

要重建相同工作负载，请准备含两份 Git 对象的本地仓库、Rust 1.100.0、两个可用的 Linux 逻辑 CPU 和全新目录。以下命令构建干净的服务工作树，对独立客户端副本应用两个上游补丁，并在计时前固定此次复现的确切 ELF 身份和计划。带调试信息的 ELF 可能随绝对构建路径而改变。发布的原始输出保留了本次候选和基线的准确文件哈希。

```sh
bash reproduce-wire.sh /path/to/nazo-state /tmp/unused-f20902-run 7,8
```
