# H5 实验裁决，分摊活键与载荷的记账成本

**H5 暂缓集成。** 结构变动时有明确的多写者收益。高频完整观测有真实代价，另有请求入口和部分尾延迟不利。A 可分别取用 [H3、H4](third.md)，不能把 H5 视为无代价前置条件。本报告由同一会话 H 实施和复核，不是人员独立验收。没有合并权限或整体验收结论。

## 冻结身份

- 基准、原 PR、H4 沿用 [第三组身份](third.md)。2026-12-12 16:02 UTC 远端 main 为 6b95449d493b72690265a5ec23ec0c7dcad1bf8e，#158 为 80b4742be2f9c97af632b66ea41bfe2097690a2f。后者相对实测 head 493ae079bae68d83fcee81c67a25ab261b977554 仅 docs 下变动。aa 与 head 用同一 ELF。
- H5 为 f166105a45436a4a76ac4e19b0eacae719573596，对 H4 单独增量。[实测工作树](fourth/fourth-trees.txt) 为 feece9834ea95f441850bf44c615e3a64320f9d3。实测 src 3e82f9b6fb8a0524bf1422402d4f3b8341eb5d85、crates 7d6d775c47e1b23e3ac53a9d7608cb8f85f65d75 与提交完全一致。清单和研究文件单独保留。未更改依赖。见[原始构建身份](fourth/fourth-identity.jsonl)和[附加链接身份](fourth/link-r4.txt)。
- 655 于 2026-12-12 15:39:29–15:55:10 UTC 实测，见[运行环境](fourth/qualify.txt)。同机固定工作量，相邻两轮逆序，未发现 cgroup 节流。调度和宿主噪声仍可能存在。此组未叠加 A 的 3737fc35 服务实现。

## 哪些工作被移除

固定大小覆盖不需要改变用量，这部分沿用 H2、H3。键数变化或长度变化在原表保护内结算。原版所有表共同修改同一组活键及载荷计数。H5 按表归入八组，改变的字段各自做一次原子增量。保留全局分配量与历史峰值。内存准入只读实际分配量，通用实现回退到完整报告，持久化实现先检查健康。完整统计与容量准入分开。每库固定多 504 B，表保护和记录没有扩大。该分组数量是本次固定设计，没有最优性证明。

直接相加会给出不可能的中间结果。[实测反例及模型](probes/README.md)保留原始失败。H5 使用顺序一致的活跃计数和报告阶段，每次只允许一个完整报告。写者在释放表保护前发现采样会使首次结果作废。如果第二次采样已经开始，未被采到的更新不能在采样结束前完成。报告不拿表锁、不执行回调，只有第二次发生重叠的写者可能等待报告保护。对一个字段，已经完成的前序更新不会被后续已计入的依赖写越过。不承诺多个字段构成单个事务快照。有限交错模型的简单求和、略过等待、H5 的非法末态分别为 684、108、0，不证明无限交错或饥饿上界。

## 数值与反例

绝对数为六轮中位。下表吞吐单位为百万次/秒，移出包含校验、同步释放和重插，算一组。direct 四调用者 64 B、256 键，TCP 16 连接 P16、64 B。批尾延迟和客户端 CPU 单列于 [medians.csv](fourth/medians.csv)。

|场景|main|PR|H4|H5|
|---|---:|---:|---:|---:|
|Native GET|124.30|128.40|128.40|129.01|
|Native SET|74.60|44.54|95.68|93.21|
|Native 80/20|99.36|81.41|111.84|112.17|
|Native MGET|22.15|22.00|22.20|22.15|
|Native GETDEL 整组|29.70|9.99|12.84|16.56|
|ByteStore GETDEL 整组|33.70|10.62|11.54|16.52|
|ByteStore 变长覆盖|74.46|36.38|41.68|49.93|
|TCP GET|15.17|7.75|7.79|7.49|
|TCP SET|13.89|6.24|6.91|6.74|
|TCP MGET4|8.66|4.55|4.46|4.65|
|TCP 80/20|14.53|7.11|7.31|7.25|
|单连接嵌入式 request GET，32 B|无对应 API|1.90|1.88|1.78|

- [原始 3,228 行](fourth/raw.csv)包括 36 个分配计数控制。[逐对变化](fourth/pairs.csv)按每轮相除再取中位。相对 H4，direct 四调用者变长覆盖、字节和 Native 移出分别 +20.03%、+42.95%、+28.51%，六轮同向。独立 [builtin 移出](fourth/owner-r4.jsonl) 的 64 B 为 29.15/9.89/13.11/15.86，16 KiB 为 4.69/4.37/5.46/5.82。[策略、移出和压力附表](fourth/extra.csv)给出所有逐轮数值。
- 按 [第三组预警规则](third.md)，H5 对 PR 的 110 格吞吐 98 格正向、CPU 97 格正向，吞吐预警一格，CPU 零格。request GET 吞吐 −5.0202%，6/6，A/A 绝对偏移 0.7415%，CPU +4.8992%，批 P99 +6.1113%。该读命令没有执行结构增量，尚不能把变化归因于计数指令。H5 对 H4 吞吐和 CPU 均无预警，但只有 53、54 格正向。单调用者 builtin 64 B Byte SET 批 P99 +16.46%，TCP 16 连接 64 B GET 吞吐 −3.10%、批 P99 +5.27%，均保留。开启 [256 MiB 准入](fourth/pressure.jsonl) 后 TCP SET 对 H4 吞吐 −3.40%、P99 +6.42%，对 PR 吞吐绝对中位约 5.88→6.37。
- 对同一 head、同一 H4 二进制，TCP 4 KiB GET P64 在第三组的配对吞吐 −2.09%、CPU −0.70%，本组却为 −8.34%、+11.18%，6/6 CPU 增加，CPU A/A 中位绝对偏移 4.29%。此处 H5 相对 H4 的反转不能充当稳定改进的证据。
- 相对 main 的 92 格可比项，H5 仍有 39 格吞吐、40 格 CPU、30 格 P99、87 格进程 PSS 预警。另 18 格在 main 没有同等 API。TCP 的完整功能执行链和进程开销仍有实质差距。进程 PSS 不能全归给引擎表。
- [完整统计](fourth/full-read.jsonl) 单线程在 1、8、256、1024 分片均约 0.8→24 ns/次。[持续统计](fourth/full-live.jsonl)中，0、1、2 个不停读取者时写者 H4 为 8.20/6.80/4.51，H5 为 8.22/4.13/3.27 百万组/秒。H5 实际读取 42,815,798 次，非法键数及载荷各 0。原 PR 评论的合计已据原始记录校正。不能把极端轮询当成普通业务频率，也不能忽略这一退化。

## 正确性与复现

[检查收据](fourth/ledger-checks.txt)含全功能库测试、Clippy、workspace 868 通过 11 忽略及额外 12 项交错测试。[独占与失败控制](fourth/ledger-getdel-check.txt)含 1,024 次四消费者单赢家、错误、panic、Write 显式屏障和 Sync 确认后强杀重开。[服务](fourth/wire.jsonl)含 WATCH、LFU、OOM、最终用量。[远端 CI](https://github.com/nazozero/nazo-state/actions/runs/48994444543)与本地控制分开。未验证设备掉电或给出生产长期上界。

```sh
repo=$(git rev-parse --show-toplevel)
d="$repo/research/pr158-session-h-embedded"
(cd "$d" && sha256sum -c SHA256SUMS)
python3 -B "$d/summarize.py" view4 "$d/fourth"
python3 -B "$d/extra.py" "$d/fourth"
python3 -B "$d/probes/observe_model.py"
bash "$d/replay.sh" "$repo" /tmp/h45-clean 3a3e49f5d21a94e023301afc30e17bcdc98d750d f166105a45436a4a76ac4e19b0eacae719573596 ledger
cd /tmp/h45-clean/emb
bash guard-check.sh "$repo"
```
