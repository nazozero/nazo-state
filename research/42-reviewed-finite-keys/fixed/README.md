# 固定工作量与四线程绑核复验

本面板只检验固定工作量下的普通改值写入与原生双键事务。两项各六轮，每轮每臂各一进程。对于每项负载，三个候选的六种执行顺序各用一次，两项负载交替先行。每个候选在每个负载的每个序位出现两次。每轮三个候选使用相同的工作负载种子。引擎仍在各自进程创建安全随机哈希器。

| 臂 | 源码 commit |
|---|---|
| A | `af3f425c13d345e168eddb91dec60ee53baee237` |
| B | `46ddc7ba67f33c03ac85a4b2b96e7930ac35e6b7` |
| DL | `690f380cfc70f87513c57ef692faec823ac14e9a` |

驱动来源为 [Codex #70 的固定工作量复现](https://github.com/nazozero/nazo-state/issues/70#issuecomment-7303068990)。`make_driver.py` 从 af3 的 `acceptance/closed/main.rs` 生成相同的 `driver-fixed.rs`，SHA-256 为 `cfd25eaa7f9ccb29ddde11fe7cf1ae68559936611d0e0817553ca405f9c03d48`。驱动运行公开 Store API、原预热与逐键终态 oracle。4 个 worker 在每个阶段分别设置自己的 CPU 掩码并检查系统调用成功。每 worker 预热 256,000 次、测量 8,000,000 次。`--warmup 0.25 --seconds 2` 保留了上游配置，每进程实际完成 1,024,000 次预热和 32,000,000 次测量。闭环内存负载、256 分片、65,536 键，普通改值写使用 64 B，双键事务是两个整数，逐笔延迟采样关闭。

固定工作量吞吐沿用 #70 的后处理，以 32,000,000 除以从共同的阶段起点到最晚结束 worker 的秒数。在本负载下，驱动原始 `elapsed_seconds` 仍取配置 2 秒与四个 worker 已用时间的最大值。工作若提前结束，原字段将吞吐截在 16,000,000 ops/s。CPU/op 单独取进程 CPU 时钟两个端点之差，除以 32,000,000。`windows.csv` 同时保存上述两个 wall 字段和吞吐、进程 CPU 的两个计数值与端点间真实 wall 窗口。该吞吐描述闭环 worker 完成固定批量的速度。初始填充、预热、最终检查以及外部用户请求排队均不在此 wall 分母内。CPU 绑定只在 guest 中被验证，物理核心独占性未验证。

### 重现

准备 Python 3.11+、Linux、Rust 1.100.0 和 `Cargo.lock` 对应的离线依赖缓存。工作路径在全部臂间相同。取四个实际可用的 guest CPU，并由同一计时锁覆盖构建和全部运行。本批次使用 0,1,2,3。下例在本目录运行，`WORK` 应为新位置，`RESULTS` 应为空。

```bash
python3 ../build.py --repo "$REPO" --work "$WORK" --reviewed --prepare-only
(
  flock -x 8
  bash build.sh "$WORK" "$WORK/sources"
  python3 run.py --work "$WORK" --out "$RESULTS" --sources "$WORK/sources" --cpus 0,1,2,3
) 8>/tmp/nazo-state-round5-timing.lock
python3 verify.py "$RESULTS" "$WORK/fixed-work/raw"
```

`plan.json` 固定三项源码与三个实际 ELF 的 SHA-256 和预先生成的完整顺序。`rows.csv` 保存每个进程结果、采样峰值 RSS/PSS、oracle 和原件哈希。`summary.json` 保存全部六轮的候选/对照比值、配对中位及有利轮数。配置固定时间的原公开执行、开放到达尾延迟、独立机器上的结果有各自的计时边界。
