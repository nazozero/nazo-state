# 最终报告与 F 交接文本复核

审查日期：2026-11-30。审查对象为 [REPORT.zh_CN.md](../REPORT.zh_CN.md)
与 [F_HANDOFF.md](../F_HANDOFF.md)。本次只读取源码、已有原始结果、收据与
测试输出，独立重算关键数字；没有编译、运行负载或改变生产文件。

本次最终审查版本的 SHA-256：

| 文件 | SHA-256 |
|---|---|
| REPORT.zh_CN.md | `7134be9e14fb7e7dac5f1b0a30b1095e071d81e7c07860bd8cc8ccec36db637e` |
| F_HANDOFF.md | `d2a0a1a7908cdb9776b03c7c41ae1266ab5673a66c8d5166a27fec3a3a5994ae` |

**结论：未发现阻断性交付错误。两份文本正确支持“保留既有默认、不采用新
候选”的决定，也明确承认旧回退尚未获得唯一因果解释。** 没有把完整测量、
正确性通过或接收端 patch 可应用误写为性能采用通过。

## 已独立复核

- **比值与不利轮数。** 直接重新读取原始 main/ablation gzip，按相同轮次
  计算 candidate/prior 后取中位数；全部五项默认负载的吞吐、精细 CPU、
  P99、P99.9 及括号计数吻合。固定拓扑 4 KiB 的逐轮五指标与中位数吻合：
  吞吐 `0.988679`、CPU `1.006660`，吞吐/CPU/P95/P99 各 `3/4` 轮不利。
  默认 4 KiB 正向中位数和它的一轮吞吐反向均保留；mixed50 P99.9 的 `3/3`
  反向未遗漏。没有使用“中位数相除”替代“逐轮比值中位数”。
- **syscall 原始相位。** 对六份 phase 文本重新按首参数的准确 WAL fd/path
  匹配，核对成功返回与字节数。candidate 四线程确为 **35 write + 205 writev
  / 240 fdatasync**，不是 241；总写入 **2,118,144 B**。其每次同步包含
  1/2/3/4 帧的次数为 `35/142/59/4`，合计 240 次、512 帧。所有小值相位
  为 53,248 B，大值为 2,118,144 B，无错误、短写或 unfinished/resumed
  条目。报告将这些数字限定于 strace 调度下的独立调用，没有混入正式性能。
- **输入与接收身份。** `835a35653b9030727714eb058f1da8a579257e26` 与补充
  `2f34ae14e57cdabd6905a75f909dd6c3336fb8c0` 在所列生产、bench、生成与
  插桩输入上无差异。两份 adoption patch 实际 SHA-256 与交接表一致；F8
  身份及仅三文件变更与接收收据一致。保存的测试日志汇总确为冻结源
  **45 ordinary + 2 doctests**、F 接收端 **59 ordinary + 2 doctests**。
  源审查先于运行测试的时间范围已解释，没有以兼容性冒充 F 性能。
- **诊断口径。** 单线程同调用最慢 1% 的 sync 占比 `96.50%–97.41%`，
  并发 condvar 占比 `68.68%–74.14%` 与已独立检查的联合样本汇总吻合。
  文本没有相加 inclusive 阶段或独立 P99，没有把 wall time 当作 CPU，
  没有把 sync span 当作纯设备时间；也明确 candidate 的 CRC 仅移位，
  仍为编码后的独立扫描。
- **host、竞品与持久化界限。** Intel/AWS 与 AMD/Azure 分面板披露，
  固定映射只支持面板内部控制。`nobarrier` 等实际挂载选项完整保留；未
  宣称物理掉电验证。竞品限定成功同步确认及所选原子操作，Kevy 的故障
  反例、单 shard tx2、RESP 总 CPU 范围及稀少长停顿均被披露。
- **内存和保留包。** allocator 请求字节的 64 B 反向保留；未将其等同
  物理复制、峰值或 RSS。PSS 一页差异未被夸大。retained README 已存在，
  明确只保留诊断最慢 1% 原始联合行，不能重建被省略的联合样本；报告
  没有将此包称为完整原始诊断档案。两份交付文本的全部本地链接均存在。

## 审查期间已完成的澄清

主作者已采纳两项建议：报告第 5 节及 F 比率表明确注明 CPU 列使用
`CLOCK_PROCESS_CPUTIME_ID` 的高精度本进程 CPU；第 4 节明确 precommit
包含 hashing、shard 获取与 callback，而非纯锁等待。报告还补充普通测试
中三个按设计 ignored 的 subprocess 入口由父测试驱动。已读取最终文本；
这些是口径显式化，数字与结论未改变。本次没有修改实质结论或结果。

更完整的数值、方法和根因边界见
[FINAL_NUMERICAL_REVIEW.md](FINAL_NUMERICAL_REVIEW.md)；系统调用和分配原始
收据的复核见 [WORK_REMOVAL_REVIEW.md](WORK_REMOVAL_REVIEW.md)。
