# #49 驻留状态与 checkpoint 编码检查点

**决定**　继续使用生产提交 `af3f425c13d345e168eddb91dec60ee53baee237`。幸存状态投影停止扩展。这个研究分支在 `452fce722bee35989c339fbfa8753c9589f42863` 上增添一个研究目录。开库、读写、提交、恢复和全分片锁语义沿用生产快照。研究补丁只改一处 checkpoint 编码并附回归测试。没有晋级生产补丁。[结果与证明](README.md) · [源码比较](SOURCES.md) · [所有文件的 SHA-256](SHA256SUMS)

| 交付 | 固定证据 |
|---|---|
| 精确生产对照与可应用补丁 | `git archive af3f425c13d345e168eddb91dec60ee53baee237`，候选应用 [checkpoint.patch](checkpoint.patch)，SHA-256 `6d1dc7e4b432cf48abcf4abb7fe38a2467e4406931001d14b25a9e973aecb8ae` |
| 公共 API 驱动 | [driver.rs](driver.rs)，SHA-256 `c513600b3fc39a12af50f9cf7e26ce4588b1215169e897b365221ad363d030dc`；两臂 109 个原生产文件及补丁后输入逐文件核对 |
| 软件与构建 | Rust 1.100.0 `0ef1bc386`，Cargo 1.100.0，Edition 2024，Postcard 1.2.0，锁定依赖，release、thin LTO、单 codegen unit。实测两个 ELF 摘要见 [run.json](evidence/run.json) |
| 完整路径 | [逐进程](evidence/process.csv)、[逐阶段](evidence/phases.csv)、[六轮配对](evidence/paired.csv) |
| 开放到达 | [24 份原始轨迹与双重摘要](evidence/traces.csv)、[维护区间](evidence/spans.csv)、[窗口](evidence/windows.csv)、[分母与分位](evidence/tails.csv)、[逐对结果](evidence/tails_summary.csv) |
| 普通文件 I/O 与内存 | [8 个独立核算进程](accounting/phases.csv)、[采样方法](accounting/method.json)、[原始调用收据](accounting/trace.log.gz) |
| 正确性 | [完整 Cargo 测试](correctness/cargo-test.txt)、[Clippy](correctness/clippy.txt)、[目录 EIO 恢复](correctness/directory-retry.json)、[分片取像模型](model.json) |

## 直接核验已存证据

在本目录执行。此路径只读已归档数据，重新核对模型及原始时间戳，无需启动引擎或重复计时。

```sh
sha256sum -c SHA256SUMS
python3 verify.py
```

每个 `.events.xz` 解压后按计划请求编号顺序存储，连续三枚 little-endian u64 分别是投递前、工作线程开始处理和调用完成的时刻，单位纳秒。第 i 笔的计划时刻为 i × 125,000 ns。投递抽样位于紧邻通道 send 之前，工作线程的起止时刻涵盖构造写值或计算读键、公开调用及读回调校验。端到端响应包括从计划到达到调用完成的全部等待。

## 重建测量

需要含生产提交的 Git checkout、Rust 1.100.0 与锁文件中的 crate 源码、Linux、C 编译器、GNU 工具及 Python 3.11+。下面的 repo 为该 checkout 的绝对路径；build、out、audit 应使用尚未写过的路径。将 work 指向要测量的普通文件系统。研究目录里的脚本可从独立 checkout 读取生产对象。实测使用六个可用 guest CPU，在其他部署按实际可用 CPU 调整或省去 taskset。

```sh
repo=$(git rev-parse --show-toplevel)
build=/tmp/nazo49-resident-build
work=/path/on/selected/filesystem/nazo49-work
out=/tmp/nazo49-resident-paired
audit=/tmp/nazo49-resident-audit
sh build.sh "$repo" "$build"
taskset -c 0-5 python3 run.py --baseline "$build/baseline-bin" --candidate "$build/candidate-bin" --work-dir "$work" --output-dir "$out" --reps 6
python3 reduce.py "$out" /tmp/nazo49-resident-evidence
python3 account.py --baseline "$build/baseline-bin" --candidate "$build/candidate-bin" --work-dir "$work" --output-dir "$audit"
(cd "$build/candidate" && cargo +1.100.0 test --offline --locked --all-features -- --test-threads=1)
(cd "$build/candidate" && cargo +1.100.0 clippy --offline --locked --all-targets --all-features -- -D warnings)
(cd "$build/candidate" && python3 tools/acceptance/check_directory_sync.py --output /tmp/nazo49-directory-retry.json)
```

计时使用单独子进程与 wait4。早期开发构建未进入任何面板。正式两臂 ELF 身份与独立核算一致。exec 后 /proc/PID/io 在此环境不可读，相应原始列留空，计数改用识别 WAL/暂存文件/目录的独立系统调用核算。全进程 CPU 包含驱动、采集、恢复检查和清理；并发维护区间中各线程可以重叠，不能与全程 CPU 相加。两臂都逐键校验所有存活值、到期键和最后热更新。postcard 的计数宽度、持久帧的完整性与全工作集的逻辑状态分别验证。设备掉电、跨库高可用、独立客户端首服时间与实际服务饱和曲线由各自证据界定。
