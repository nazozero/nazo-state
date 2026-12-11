# Session G — 追加六格 KV-only TCP 控制

## 状态与冻结顺序

这是独立追加面板，不修改或重跑已冻结的主 Native packed 研究及 18 格 Native/EmbeddedCommands 控制。

六格合同于 **2026-12-11 15:52:10.034493 UTC** 冻结，SHA256 为 `91b239c43b2cda3a0d1f48edb1949067a4c3d3bf2d418c41334e6214ff28847a`。冻结发生在本复核会话读取主面板性能数据之前；当时仅确认主流程已结束。新增格来自已确认的覆盖缺口：主 TCP 面板的 KV 查询先预置全部 TS cohorts，而 18 格普通路径控制只有 Native/EmbeddedCommands。

固定执行 **Memory / Write / Sync × KV GET / KV SET** 全部六格。主面板或其他控制面板的 AA/AB 数值不参与选择格子、门槛、时长或 seed。`contract.json` 已固定，不再因实现准备而改写；`implementation-manifest.json` 单独绑定后续脚本/说明文件及同一合同。须经 root 审阅发布后再执行。当前阶段只有轻量只读 preflight，没有产品、正确性、持久化或性能通过结论。

## 产品和可复用基础

- 完整功能基线 `6d3a294a5842630c5371b8abed2e6cbaa12bdd24`，完整功能候选 `8c6b5d27d3cb7fa3b68932164bafcab8c4f77fe6`；只用主研究已构建的实际 server ELF。
- 不重新编译或链接，不修改产品，不改写原始 build manifests。运行前复用已审核 18 格包装器的原 manifest/source relocation、干净 Git 身份、Cargo artifacts/features/profile 和实际 ELF 校验。
- 直接复用不可变 `cf95c20ee92f00dc7ee46ec387b15a048a8bea16` 的 corrected `pr158_session_g/run.py`，固定 SHA256 `061b30fc74c817b4c05b3cb70094d83dcded23d2a6ada03f2692c6c5b0a74aea`。
- 两臂 TCP client **始终使用 baseline 的同一个 `wire-driver` ELF**。选中服务的 server ELF 与共同 wire ELF 在新 TCP 专用原始结果审计中分别绑定。绑定依据是固定 runner 在每次调用中校验并执行的路径、原 manifest 和执行日志；没有另做 `/proc/exe` 身份快照。
- 复用 18 格包装器的输入校验、固定四对摘要、cooperative lock 和子进程组清理；没有复制旧 35 KB artifact verifier，也没有伪装成 Native/Commands 来复用不适用的结果审计。

依赖文件为相邻目录 `../packed-controls/panel.py` 及其固定 `contract.json`，两个 SHA 都在新合同中固定。它们保持原样，18 格的自身文件身份检查继续生效。所有 Python 导入禁止写 bytecode。

## “idle”的精确定义

每次 invocation 使用独立新服务进程和新临时存储；共享 driver 的 KV plan 在进入任何 TS/TopK/HLL 分支前返回。setup 只有 DEL 和 SET X；KV GET 的测量批次只有 GET X；KV SET 的批次为 SET Y、SET X；预热、初始检查、最终检查与 Write/Sync 退出后重开检查也仅执行相应 KV 操作。没有 TS、TopK、HLL 请求或数据，不继承前一格的数据。

这证明的是 **完整功能服务只接收普通 KV 请求、没有这些能力的数据**。它不等于编译关闭或运行时禁用这些能力，也不证明初始化时零分配。完整功能 `Waiters::default()` 已知含 TS Coordinator，Coordinator 自身包含 `Arc<AtomicUsize>` 等空协调状态。构造器与通用服务启动成本仍存在；本面板没有逐项初始化或堆分配归因。

和主研究的“已有 TS 数据时执行 KV”控制不同，这六格不执行 `seed()`。合同中的 `points=1024` 仅保持共享 runner 参数一致；KV 的早返回路径不会据此创建任何时间序列。

## 固定计量与验收

每格固定 AA 四对同一 baseline ELF，随后仅当该格完整 AA 通过才运行 AB 四对。seed 15813 对应 AB / BA / AB / BA。AA 每次 1 秒、AB 1.5 秒、至少 1,000 个 batch、最多 15 秒、固定 4 个预热 batch。

AA 配对比率中位数门保持原定义：commands/s、服务 CPU/command、服务 RSS、服务 PSS 均为 0.95–1.05；P99 为 0.85–1.15，含边界。任何未知或零分母保留原 pair，使整项 median 为 null。无删除、补零、AA 偏差扣除、自动重试或跨研究池化。AA 失败只跳过同一格 AB。AB 的不利方向、超过门槛、样本/时间/WAL cap 不足均完整保留；没有自动采纳。

**资源范围**：固定 shared runner 在 TCP ready/measured 屏障处采集 **服务进程** CPU/RSS/PSS；不采 client CPU，不是服务与客户端总成本。吞吐为真实 command 数；KV SET 一批两条命令，P99 是完整两命令 batch。一个 closed-loop TCP client，pipeline=1；保留共享 helper 的服务 launcher，`CONNECTION_LIMIT=len(server_cpus)`，不为这项追加研究改变连接准入。CPU affinity 仅代表不同逻辑 CPU，不推导物理核独占。

不另行观测网络字节、重传、启动阶段分配或设备写放大。RSS/PSS 是屏障总量，VmHWM 是进程生命周期峰值，不能将差异归因为匿名堆、映射代码或共享页。

## WAL 与持久化

保持 source-v1 已证明边界及源对象一致性检查：KV SET setup 1 MiB、每 batch 256 B；KV GET setup 8,192 B、每 batch 0 B；总 WAL cap 512 MiB。四次预热后持久化 KV SET 最大测量 batch 数仍为 **2,093,052**，不因新面板调高。

固定 runner 实际检查 `NZSTATE1` magic、WAL 逻辑字节上界，并在终止原服务后使用同一个存储重新启动相同服务 ELF，要求最终 checksum 一致。新审计复算 raw WAL 字节界、cap 与重开结果。WAL 临时 body 沿用原 runner 生命周期，不重复存储大文件；因此 header 成功检查是固定执行代码和完成记录的证据，不能冒称重新检查了未保留的 WAL body。没有物理断电证明。

全六格且所有 AA 通过时，计时间隔总请求为 **120 秒**。最多 96 次计时 invocation；若都延长到 15 秒，则为 1,440 秒，另加 setup、服务启动、检查和重开。stage 预算 240 秒、每个 driver barrier 90 秒，产品验收完成后全部 stage 预算 1,800 秒。预算不保证极慢环境中全格完成；耗尽保存断点，不扩大预算后自动续跑。

## 只读 preflight

```bash
taskset -c 6-8 python3 -B \
  /workspace/scratch/024e410a9d99/g-results/packed-idle-tcp-controls/preflight.py \
  --repo /workspace/scratch/024e410a9d99/nazo-state-g-study \
  --shared-run /workspace/scratch/024e410a9d99/g-results/offline-review/hll-restored/pr158-session-g-full-hll-restored/harness/tools/redis_compat/pr158_session_g/run.py \
  --output /workspace/scratch/024e410a9d99/g-results/packed-idle-tcp-controls/preflight.json
```

preflight 只检查源码身份、protected Git objects、四对顺序、固定门/字节界和合成数据；用少量临时 JSON/histogram 演练真实 TCP 结果审计，并确认错误 client SHA 被拒绝。实际 CLI plan-only 入口以 mock 禁止产品验收/进程启动。不会启动编译、服务、工作负载或取得正在使用的 heavy.lock。

## 待 root 审阅发布后执行

输出目录必须尚不存在。主研究必须 `complete=true` 且无 failure。以下命令取得既定同一把 heavy.lock 的非阻塞排他锁，持续持有到本面板结束；不能与任何其他编译或计时并行。

```bash
python3 -B /workspace/scratch/024e410a9d99/g-results/packed-idle-tcp-controls/panel.py \
  --repo /workspace/scratch/024e410a9d99/nazo-state-g-study \
  --shared-run /workspace/scratch/024e410a9d99/g-results/offline-review/hll-restored/pr158-session-g-full-hll-restored/harness/tools/redis_compat/pr158_session_g/run.py \
  --protocol-output /workspace/scratch/024e410a9d99/g-packed-study-results \
  --output /workspace/scratch/024e410a9d99/g-packed-idle-tcp-controls-results-v1 \
  --server-cpus 0 --client-cpus 2 \
  --lock /workspace/scratch/pr158-coordination/heavy.lock \
  --execute
```

若外层 shell 已以 FD 9 持有同一锁，加 `--lock-fd 9`；包装器核对 device/inode 并沿用该锁，不解除外层持有权。执行时外层进程允许 CPU 集必须含 0 和 2；只读准备阶段的 `taskset -c 6-8` 不应套在这个实际实验命令外。

完整原始结果、每次 histogram、stderr、初始/重开日志、准确 runner argv、返回码与时间保存在新输出目录。异常或取消会清理 stage 自有进程组、保留首次错误和部分观察。报告 status 的完成只代表计划处理完毕，不能代替性能、语义或最终集成验收。
