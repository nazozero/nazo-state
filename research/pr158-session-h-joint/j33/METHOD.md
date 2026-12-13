# H · J33 完整默认构建的验收边界

## 实测对象

* PR 基准 [3484d69a](https://github.com/nazozero/nazo-state/commit/3484d69a4bc2d53e0fdf56dbe58892ff040b7309)。anchor 按 [A 的组合](https://github.com/nazozero/nazo-state/commit/6e3e7b702e1b67314ed31a56c7298ca3f620c8f1) 恢复，src、crates、Cargo.lock 三元组为 75e65c80、a932cbdc、a11a71c3。两提交构建输入一致，组合归档另有四个未参与构建的 tools/research 脚本。self 是 anchor 的同一文件。
* H [f20c5f22](https://github.com/nazozero/nazo-state/commit/f20c5f22abab758d79b6aead379c1376802a3ffa) 直接从 3484d69a 产生，Git tree 为 8d1a57bce65a0b6fa8e9cc0f6ec6fdbf894c4dcc。实测 local 的 src、crates、Cargo.lock 为 ad08cee7、288b5697、a11a71c3。在两个独立 CNB 工作目录用 Rust 1.100.0，cargo build --locked --release -p nazo-state-server --bin nazo-state-server，保留默认所有功能，不修改分配器。main 6b95449d 复用各自已核查的发布物。主线的命令能力和内存观测与 PR 不同，不能当同功能回退判定的唯一标准。
* iqu 服务 cpu 144–147，客户端 143、148–150。pu5 服务 168、170、172、174，客户端 176–191。原生调用者分别从 144 或 168 每隔两个逻辑 CPU 启用。两机只做同机同轮配对，未获物理核独占或硬件计数器归因。
* [预设](SCOPE.md)、[驱动](link.sh)、[控制](gate.sh)、[验收](time.sh)、[收据](raw)与[完整重放](../j10/REPLAY.md)。各版使用同一份 J29 抽样源码。每个原生调用者有 64 个独立键，报告每 16 笔轮换抽取一次的单命令耗时及整个进程 CPU。TCP 预热后循环校验每笔响应与所有最终值。吞吐按已完成命令，P99 按整批往返，CPU 公式为进程运行时间差除以命令数，客户端另列。MGET 四键算一条命令。PSS 为进程快照，不能推导单个表的分配量。从同一个 ELF 随机交错反序取得的变化量只表征同组波动。
