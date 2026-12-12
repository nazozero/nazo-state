# H2 · 默认访问策略下保留原桶位

结论：建议 A 将 a89952fb1ddbe5251979aca60f5b390388ad8534 的**累计 src 差异**纳入组合复验。未修改 #158 分支，也不替代 A 的最终验收。H 实施并复测，无人员独立性。H1 反例见 [首轮](README.md)。

## 身份与合同

- 2026-12-12 13:27:30–13:37:57 UTC，655。base、head、aa 同首轮，实际 ELF 不变。[second](second) 中 ship 为 H2。实测 Git 树 470d57bb1fcee95f17f8c1724f89f75600a70dc0，src 6f0fa0b871539d4f67d80412da77d8819231b437，与 a89952fb:src 一致。crates、Cargo.toml 和 Cargo.lock 与 head 相同。测量树不带 H 证据及更新后的清单。见 [H2 身份](second/identity.jsonl) 与 [原三臂身份](results/identity.jsonl)。
- H1 组合源码加 a89952fb。服务文件、运行模式、哈希、锁、默认访问策略、回复顺序、持久化编码均未改。与 A 的 singleton 分支有源级重合。建议检查 `git diff 493ae079 a89952fb -- src`，按机制择取，勿把 H 和 A 的收益相加。
- 在原 exclusive guard 内仅对同长度、同绝对期限、仍存活的 compact owner 复用位置。回调运行后再取访问字，按原时序通知观察者、写入、处理零访问字、标记修改。受跟踪的有限期限可能在回调中越界，仍重新判断。结构变化、heap 所有权移交、搜索元数据保留原路径。没有后台统计、丢弃事件、分片读遍历或新增常驻字段。

## 证据

[原始行](second/raw.csv) · [绝对中位数](second/medians.csv) · [六轮逐对变化](second/pairs.csv) · [调度控制](second/qualify.txt) · [测试](second/stable-checks.txt) · [真实协议](second/wire.jsonl)。单位和方法同 H1。以下每个格是独立的绝对中位，按 **吞吐 M/s、CPU ns/次、整批 P99 µs、进程 PSS KiB** 排列。不同接口批尺寸不同。

|真实入口|main|#158|H2|
|---|---|---|---|
|Native GET 4×64 B|126.81 / 30.3 / 3.14 / 2887|128.41 / 30.4 / 3.12 / 4414|130.14 / 30.4 / 2.97 / 4457|
|Native SET 4×64 B|73.37 / 53.2 / 5.38 / 2891|37.36 / 104.6 / 10.34 / 4422|95.54 / 40.7 / 3.92 / 4416|
|Native 混合 4×64 B|97.18 / 39.2 / 3.97 / 2876|75.61 / 51.3 / 5.36 / 4414|99.72 / 37.8 / 3.74 / 4387|
|Native 移出重插 4×64 B|29.58 / 133.0 / 12.34 / 1720|9.65 / 408.2 / 35.80 / 3305|12.40 / 314.9 / 27.38 / 3312|
|TCP16 GET64 P16|15.01 / 260.6 / 30.24 / 3124|7.49 / 520.7 / 57.39 / 10042|7.15 / 528.0 / 63.33 / 10148|
|TCP16 SET64 P16|13.82 / 282.4 / 32.55 / 2968|6.16 / 634.7 / 68.77 / 9940|6.90 / 570.7 / 61.71 / 9861|
|TCP16 混合 P16|14.55 / 268.9 / 30.34 / 3096|7.07 / 551.5 / 59.92 / 10183|7.38 / 533.7 / 57.45 / 10184|

- 相对 PR，110 格中 97 格吞吐配对中位向好，76 格提高至少 5%。无人为加权。吞吐、CPU 各 0 格触发预设筛查。相对 main 的 92 格中吞吐 39 格、CPU 41 格触发，含全部 11 个 TCP 格中的 9 个吞吐项。服务默认依赖下 45 格原生吞吐 18 格触发，direct 36 格 12 格触发。不存在已经全面追平的结论。
- TCP 16 连接 64 B SET 相对 PR 六轮吞吐、CPU、P99 同向改善，配对中位 +11.75%、−10.01%、−10.73%。[三臂直接对照](second/contrast-r2.jsonl) 复用原 ELF，head/H1/H2 6.258/5.793/6.922 M/s，CPU 625.8/672.9/566.9 ns。此文件、path-r2 和 syscalls-r2 中 ship 指 H1，stable 指 H2。计数见 [syscalls](second/syscalls-r2.jsonl)，不参与计时。
- [路径对照](second/path-r2.jsonl) 每臂同一 ELF 运行 10 个公开操作/配置组合，各 6 轮。64 B 单调用者，默认服务链接的核心，非 TCP。LRU order CPU 分别 123.7/128.0/101.8 ns，LRU raw 122.0/122.1/121.6，关闭 tracking 的 order 60.1/42.4/43.7，关闭 tracking 的 update 56.0/34.9/39.2。后者 H2 相对 H1 仍付出代价。LFU、LRM 单列。最初 [live 预筛](second/path.jsonl) 使用特性对齐的独立库，仅作方向筛选，[身份](second/live-id.jsonl)。当前输出代码形状也有变化，不能把全部 ns 差异归给某条指令。
- GET64 短窗 −5.22%（4/6 不利，AA 7.38%）。[一次固定 3 倍工作量复核](second/read-r2.jsonl) 同一 ELF、无重编，head/ship 7.735/7.733 M/s，配对 −0.40%，AA 1.28%。GET 4 KiB 长窗 3.782/3.626 M/s，5/6 不利，−4.01%，AA 3.99%，CPU +2.97%，P99 +2.43%。保留为风险，无稳定的因果判断。[前后调度检查](second/cpu-check-r2.txt) 不能证明逐窗独占。
- A 原夹具 Native 32 B SET 37.79/14.87/34.65，NX 已存在 34.24/23.58/31.32，短队列 12.53/8.45/10.50 M/s。8K 队列及 PUSH 提升不抵销短队列和可变长度的损失。PSS 受完整链接特性、文件页、控制对象和夹具影响，仍明显高于 main。
- fmt、workspace 全特性 Clippy 及 865 通过 11 忽略；库 all/default/no-default 分别 264/109/102 通过。另注入 A 的 12 项交错测试通过。原有 default/no-default 构建警告保留。实测覆盖不构成未测试配置的证明。

## 重放

```bash
d=research/pr158-session-h-embedded
python3 -B "$d/summarize.py" view "$d/second"
repo=$(git rev-parse --show-toplevel)
bash "$d/replay.sh" "$repo" /tmp/158-h2-clean a89952fb1ddbe5251979aca60f5b390388ad8534
cd /tmp/158-h2-clean/emb
bash guard-check.sh "$repo"
(cd tcp && python3 panel2.py head,aa,ship 3 04)
# 用 replay.sh 的 H1 库、H2 库和 head 重建分路控制
ln -s /tmp/158-h1-clean/emb/ship h1
python3 path_control.py make
for a in head h1 ship;do bash path_link.sh "$a" builtin;done
H_CORE=168 python3 path_control.py head,h1,ship 6
```
