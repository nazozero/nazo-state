# Tracking read shell：独立源码与 30 项正常语义门禁

此研究保持 `3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a` 为固定基底。共同源只增加两个正常 tracking read oracle，候选仅把原 read eligibility 入口与原活跃主体分离。全部旧 completion/integration 测试正文不变。没有把后续 Lua、TimeSeries、Native 或 metadata 候选叠进这个对照，也不将其结果迁移到最新 PR 头。

本包源码准备阶段没有编译或执行 Rust 产品。真实 source commit/tree/files 必须先由 freeze_helper.py 本地从 Git 逐项核对；未绑定的 product-pins 会直接拒绝执行。主控负责研究分支发布，不另开或合并 PR。

## 精确执行合同

| 配置 | 实际 libtest tracking 清单 | 选定 lib 正例 | 原 integration 正例 | 每臂执行 |
|---|---:|---:|---:|---:|
| full default | 16 | 6 | 2 | 8 |
| --no-default-features（无 Lua） | 15 | 5 | 2 | 7 |

两配置各有 parent/candidate 两臂，共 **30 次计划正例执行**。清单读取不执行其余原有测试。full 多出的选定项是已有 Lua completion 测试；原 integration 在无 Lua 配置中使用自己的已有 MULTI 分支。具体名字与 feature 集合全部固定在 gate-plan.json。

新增两项只使用正常 pending/read/finish/Drop、nested writer、staged configuration 与 Atomic 退场协议，不添加故障注入或新负控。原两项 client_tracking integration 真正经过 EmbeddedCommands、Native host write、Memory/Write/Sync/reopen 与事务发布边界；直接 tracking 单测不冒充 TCP 或持久化测试。

每个源码/配置单元使用不存在的新 target，在一次锁定 Cargo 调用中构造实际 server libtest 与 client_tracking integration ELF：

```text
cargo +1.100.0 test --locked -p nazo-state-server --lib --test client_tracking [--no-default-features] --no-run --message-format=json-render-diagnostics -vv
```

所有实际本仓 producer 必须 fresh=false。primary producer 明确要求 core lib、server lib、server libtest、client_tracking test；Cargo 允许为 integration 额外构造唯一 server main binary，它不执行、不作为测试或性能正文归档。实际两种测试 ELF 的完整正文必须保存并验证 gzip roundtrip；测试后再重哈希。

实际 Cargo profile 与 features，以及对应 rustc 源路径/类型/--cfg 和代码生成参数必须一致。O0、CGU256、debug0、LTO off、assertions/overflow checks 开启、panic unwind、jobs1、incremental0；不允许 CPU 特化。rustc verbose reader 在 shlex 前先精确选择 core/server/client_tracking crate token，避免依赖多行环境字段污染 shell 解析；全部依赖闭包依然从完整 Cargo JSON 检查并在两臂比较。

两个实际 ELF 先列清单，再逐一运行选定名称，使用 --exact --nocapture --test-threads=1。每项必须真实宣布一次、名字一致、1 passed/0 failed/0 ignored/0 measured、exit0，无额外 Rust panic、超时或信号；零测试不算成功。任一阶段或测试失败仍归档实际原始输出，并使该单元与总 pair 拒绝通过。这里没有可接受的预期 101。

owned.py 和 cargo_messages.py 字节复用实际已审 helper 0e42906bad75aca1360a2542842ed8a5ec7e8c88。Evidence 只替换 schema 名；环境、source/helper 检查沿原函数。每个子进程独立 session、wait、进程组消失与退出码都保留。owner 不确定时禁止继续执行及归档大正文；pair 在缺失或失败单元时写明确 refusal。并行只有云端独立 job，单个测试始终串行。

## 正确性与性能边界

30 项只验证冻结的 full/无 Lua 模块组合及所选协议。它们不替代完整 CI、已有 TCP client_tracking.py 或最新 PR 组合复核。原正常服务/五 driver/六 ELF 的 O3、CGU1、ThinLTO、debug1 构建另行准备和验证；禁止用本 O0 ELF 给出性能结论。

普通 TCP135/Commands81/Request81 与活跃 tracking 工作量都需要等价实测后才可采用。实际候选调用者与 read_active 的 text/frame/call topology 必须核查：#[inline] 不是已消除 dormant 栈帧的证据，活跃路径新增调用、代码体积或 CPU 代价也不能隐藏。此候选不修改 Read::finish、Drop、key extraction、原子排序、Activity、replication capture 或诊断；不混入另一个优化以掩盖结果。

完整 source manifests、共同测试 pins、producer logs、raw test stdout/stderr、所有 owner 与实际 ELF body 都是验收输入。所有 source-only、离线解析输入、实际 Rust 测试和正常性能实验分别标识，不把历史通过结果套到新身份。
