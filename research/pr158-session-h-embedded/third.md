# H3 与 H4，保留准入保护和移交 GETDEL 结果

交 A 分项整合。H 实施并复测，未签署人员独立性、完整 #158 或生产合并资格。A 的 3737fc35c8efe0d2ec1b2baa2989c8ba59e11959 与 H2 共用 src 6f0fa0b8。临时索引从该组合应用 `git diff a89952fb 3a3e49f5 -- src` 得到与 H4 一致的 src。以下测量没有混入 A 的服务改动。

## 实测身份与方法

655 主面板于 2026-12-12 14:47:39–15:00:35 UTC 运行。原始基准、编译条件和限制见 [H1](README.md) 和 [H2](second.md)。[构建收据](third/third-identity.jsonl) 固定编译器、特性、锁文件、各二进制 SHA-256 与 Build ID。[环境](third/qualify.txt) 记录固定 CPU 和配额，进程没有观测到 cgroup 节流，不能排除宿主干扰。

|测量别名|实际来源|实测树或约束|
|---|---|---|
|base|6b95449d493b72690265a5ec23ec0c7dcad1bf8e|main|
|head / aa|493ae079bae68d83fcee81c67a25ab261b977554|#158，同 ELF 双别名。efc426a2 仅补文档及清单|
|stable|a89952fb1ddbe5251979aca60f5b390388ad8534|仅专项，H2|
|ship，专项名 relay|5049a249a37efcae02f5d4d4566426cd0dcf0b4b|44bd36b8b00bf5db4d6fdcb3f5d156a27a5c89e2，src 549945da735ca96951c72d59154c5358e55a61ba|
|carry|3a3e49f5d21a94e023301afc30e17bcdc98d750d|739fb3c9de9db5af0d01227310a86cd8570adf9f，src 2ec9d3fdb4eb8c06e3615b274e318c2506b956cd|

H3、H4 实测树含 head 仓库文件和指定 src。提交时更新清单与证据，不声称重新链接会得到相同机器码。crates、Cargo.toml、Cargo.lock 与 head 一致。direct 只构建默认库，builtin 用实际默认服务链接的库。TCP 使用实际默认服务和相同客户端。各层分开比较。

## 因果证据和代价

- H3 消除开启访问策略时的二次独占。沿用第一次写保护，在其内确认 Search 世代，然后把已有保护交给观测写入路径。散列、持久化与观测策略均未更改。4 种策略 × WATCH 开关 × 5 个操作的计数为 head/H2/H3/H4 各 40/75/40/40 次。[注入点](count_guard.py) 和 [重编收据](third/counts-proof.txt) 单独验证，不参与计时。LRU Native 单调用者 SET CPU 为 126.72/114.48/101.27/101.34 ns/op，H3 比 H2 逐对中位低 11.40%。含重复探测或漏掉交接的其他尝试见 [消融](probes/README.md)。
- H4 把已有的字节所有权移交扩展到 Native::getdel。仅在没有 Search 索引依赖时复用表的原保护。校验类型后再删除，按原规则处理过期、通知、目录与解码。活动索引仍走原事务。通用后端默认实现维持既有编辑语义，引用和 Arc 转发。测试包括错误类型、验证拒绝、panic、TTL、四个消费者唯一成功和持久化重开。没有更换分配器或延迟释放。
- [结果移交专项](third/extra.csv) 使用完整 GETDEL、比对、同步析构和重插，每次组合算一次。H4 对 H3 单调用者 4/16 KiB 吞吐 +22.33%/+26.78%，四调用者 +4.43%/+29.06%。四调用者 16 KiB 的绝对值为 main 4.99、head 4.37、H3 4.51、H4 5.84 百万组/秒。单调用者 8/32/64 B 分别 −6.47%/−4.95%/−3.34%，四调用者 8 B −3.12%。小值从表内构造结果，不具备等量的已有堆缓冲可移交。
- H4 对 H3 的 Native queue8、queue8192 吞吐 −5.72%、−7.11%，CPU +6.07%、+7.66%。[同文件复核](third/queue-gap.jsonl) 两原 ELF 的 .text 逐字节相同（3,574,170 B），装载段差异只见 Build ID 和 .data.rel.ro 的源码行号。三倍工作量，同一 ELF 另建两份独立文件，每轮交错。queue8192 原件 H3/H4 10.82/9.75，两份副本 10.60/10.57、10.76/10.55 百万次/秒。不能归因于 GETDEL 执行或特定硬件机制。四连接 push 的批 P99 对 H3 也有 +18.12%（+10.4 µs）反例。全部保留。

## 默认发布面板的绝对中位数

每格六轮，单位百万次/秒。嵌入式为 direct 四调用者、每人 256 键、64 B，TCP 为 16 连接 P16、64 B。MGET4 以四键命令为一组。独立运行的专项不混入表内。

|入口|main|#158|H3|H4|
|---|---:|---:|---:|---:|
|Native GET|129.59|129.45|127.61|133.35|
|Native SET|75.10|44.63|96.44|96.05|
|Native 80/20|102.93|82.42|113.24|110.57|
|Native MGET4|22.44|21.77|22.37|22.39|
|Native GETDEL、校验、析构和重插|29.48|10.01|12.86|12.86|
|ByteStore 变长覆盖 64↔65|76.50|37.03|43.00|42.08|
|TCP GET|15.36|7.58|7.67|7.70|
|TCP SET|14.41|6.17|6.70|6.88|
|TCP MGET4|8.79|4.49|4.40|4.50|
|TCP 80/20|14.85|6.99|7.11|7.26|

[原始 3,228 行](third/raw.csv) 中 36 行单独计分配，其余按 [绝对中位数](third/medians.csv) 和 [逐轮百分比](third/pairs.csv) 汇总。CPU 为整进程 ns/op，TCP 客户端另列，批 P99 为 µs，PSS 为 KiB。按轮相除后取中位，与中位数之比不同。预警需要至少 5/6 不利，幅度至少 5% 且大于两倍同 ELF A/A 中位绝对偏移。它帮助排序，不构成等价性检验。

相对 head 的 110 格，H3 有 101 格吞吐正向、99 格 CPU 正向，H4 为 102 和 104 格，均无吞吐或 CPU 预警。H3 仍有一个单调用者 64 B Byte GET 的批 P99 增加约 0.31 µs。与 main 等价的 92 格中，H3 有 39 个吞吐、42 个 CPU 预警，H4 有 42 和 44 个。另 18 个命令及请求 API 在 main 无同等入口。不能把对 PR 的恢复当成对 main 全面无回退。列表 8192 元素有明确优势，8 元素、结构变化和 TCP 仍有成本。

## 复核

[H3](third/relay-checks.txt) / [H4](third/carry-checks.txt) 运行格式、全特性 workspace Clippy 和测试，分别 865/867 通过，各 11 忽略，另有 12 项引入的交错测试。[服务验证](third/wire.jsonl) 覆盖 OOM、LFU 和 WATCH。[进程故障控制](third/getdel-check.txt) 为 Write+显式屏障及 Sync 事务确认后 SIGKILL 重开，不是设备掉电。CI [H3](https://github.com/nazozero/nazo-state/actions/runs/48985059807)、[H4](https://github.com/nazozero/nazo-state/actions/runs/48988989099)。

```sh
repo=$(git rev-parse --show-toplevel)
d="$repo/research/pr158-session-h-embedded"
python3 -B "$d/summarize.py" view3 "$d/third"
python3 -B "$d/extra.py" "$d/third"
(cd "$d" && sha256sum -c SHA256SUMS)
# 新目录，要求本地具有 replay.sh 和 guard-check.sh 所列研究 Git 对象
bash "$d/replay.sh" "$repo" /tmp/h34-clean 5049a249a37efcae02f5d4d4566426cd0dcf0b4b 3a3e49f5d21a94e023301afc30e17bcdc98d750d
cd /tmp/h34-clean/emb
bash guard-check.sh "$repo"
H_CORE=168 python3 -B queue_gap.py
```

专项原始数据采用 relay 名，重放时转换 ship 别名。无 PMU 或物理核独占保证，不据此判定缓存行、NUMA 或指令布局的因果。
