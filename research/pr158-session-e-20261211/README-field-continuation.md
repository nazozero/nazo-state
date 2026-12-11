# Field：一次有限的独立后续实验

`field_continuation.py` 保留原 Field 完整面板、精确产品提交、driver、summary 和 A/A 门，仅把每个面板拆到独立 runner，固定为 **A/A 六对 × 每次 5 秒，随后 A/B 六对 × 每次 5 秒**。这是预声明的一次后续实验，不续写旧输出，不自动重跑，也不承诺更长窗口一定通过。

## 已保留的前一轮失败

[run 48771722935 / artifact 16517741293](https://github.com/nazozero/nazo-state/actions/runs/48771722935/artifacts/16517741293)，研究提交 `3258334140f726d0d6458d3127873dcaccc8f21f`，原 ZIP SHA-256：

```
e49700843c7c3ebd7715fc4d8366ca419923bdc420ce85bc5b43e7b94c2410f3
```

两版构建、各 25 格双 alias 功能预检和早期 A/A 通过。Query A/A 的 80 次运行回复均验证通过，但以下四个有效性门失败，原轮共保留 228 次运行。原轮没有 Query A/B、Refresh 或 Rebuild 性能观测。

| 原一秒 Query A/A 格 | baseline_b / baseline_a 的成对中位数 | 原有效性范围 |
| --- | ---: | ---: |
| Hash n4096 / 0 字段 P99 | 1.234220328946441 | [0.85, 1.15] |
| Hash n4096 / 9 字段 P99 | 0.7490730146906441 | [0.85, 1.15] |
| 普通 TCP KV CPU/op | 1.072388804518988 | [0.95, 1.05] |
| 普通 TCP KV P99 | 1.3977047364619883 | [0.85, 1.15] |

这些是同一 baseline 的 A/A 失败，不能归因 Box 改动，不能作为候选性能回退。后续结果必须与本次失败并列保留，不合并样本、不替换、不扣除 A/A 差异、不移除失败格。

## 冻结的执行范围

每次调用只接受 `query`、`refresh` 或 `rebuild` 中一个面板。`fields.blueprint()` 原顺序和全部 case 原样复用，含每个面板的 Native、Embedded、TCP 普通 KV 控制；不重复 early A/A，不新增产品代码或 shared hooks。

| 独立面板 | 格数 | A/A 次数 | A/B 次数 | 纯计时下界 | 全部阶段通过时总运行数 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Query | 10 | 120 | 120 | 1,200 秒 | 340 |
| Refresh | 9 | 108 | 108 | 1,080 秒 | 316 |
| Rebuild | 9 | 108 | 108 | 1,080 秒 | 316 |

总运行数另含两版各 25 格、双 alias 的 100 次一毫秒功能预检。纯计时下界不含初始化、完整字段验证、构建、链接、进程退出或归档。

执行顺序固定为：Rust 1.100.0 身份核查 → baseline 构建及冻结 → Box 祖先链核查 → Box 构建及冻结 → baseline 和 Box 各自完整功能预检 → 本面板 A/A → 仅在所有 A/A 门通过后立即执行本面板 A/B。中间没有第二次编译或新预检。每个 case 六对交替 AB/BA，两个方向各三对。不同面板应由三个独立 Linux runner 执行，矩阵 `fail-fast: false`。

| 角色 | 精确提交 | 精确 tree |
| --- | --- | --- |
| baseline | `3207c15d75d926846fde6d3e368d4de81a4dca3d` | `c91a238e945668baa3a291efc6ee47609bcacc4b` |
| Box | `db0c68e76888dfab9f7cb15ba19e027f4bb81852` | `8c823ca58e50cd636ca35646c6ded9a233256c8d` |

继承 `FieldStudy.verify_lineage()`，核查中间布局提交 `691a6d3d994041728e4b0f8ba3968b62448ce457` 及其后的四个测试/文档路径。继承共享 builder 的同一绝对产品源码路径、真实 Cargo JSON 特性核查、完整 source 前后清单、依赖 CAS 冻结、ELF 和 driver 身份；统一 release O3、LTO off、debug 0、CGU 128、jobs 2，core 八特性，server 五个顶层特性。原 `field_study.py`、`ci_study.py`、`build_drivers.py`、`run.py` 和 driver 均不修改。

`field_driver.rs` 必须保持前轮 SHA-256 `5da7f6f61457e117669c40517dad98b101ceb0ec59c8369d8d34001c56a11d68`；plan-only 也检查这一点。仅选择原 `native`、`service`、`field` 三个 driver。所有脚本、原 Field 说明及本 wrapper 随输出冻结。

## 原门、指标和解释边界

A/A 使用原 `field_summary()` → `paired_summary()`，逐格检查成对比值中位数：吞吐和 CPU/op 均为闭区间 `[0.95, 1.05]`，P99 为 `[0.85, 1.15]`。任一门失败就保留全部结果并非零退出，本面板 A/B 不执行。脚本不接受覆盖 pair 数、时长或阈值的参数，也不通过排序或裁剪样本选择结果。

全部计时和 oracle 成本保持原样：测的是公共操作加序列化、独立整数模型的距离扫描/完整排序、回复验证/摘要及结果释放；吞吐还包含 histogram/timer 记账。它不能分离出字段容器自身的成本，也不能通过扣掉 oracle 推算容器收益。普通 KV 控制仍在完整 feature 构建中执行。Query 的 0 字段是 TAG-only Search 控制，普通 KV 是另外三格。

P99 的每次字段运行 10,000 操作门槛只用于样本披露；低于它不能免除 A/A 门，达到它也不保证尾延迟稳定。Ready 与 measured 的 RSS/PSS、操作数、refresh phase、旋转字段数、model digest 原样保留；内存是整个进程的两个观测点，不是峰值或索引独占内存。不同速度产生的不同更新次数与 allocator 历史不归一化，不扣成本。TCP 服务器与客户端 CPU 单列；这些控制没有扩大到 TCP Search 或跨节点能力。Rebuild 仍是整个 `SearchIndex` 的 drop/new/refresh，不是 FT.DROP/CREATE 或恢复实验。

本轮不新增数据形状：增长点 9/11、64 字段、Hash/JSON 多向量与零字段沿用原面板；1023 字段仍只在小数据功能预检中出现。结果不自动选择 winner；VM 同宿主干扰和宿主隔离都没有被更长窗口证明。

## 使用与归档

仅生成计划、冻结文件并校验参数；此模式不启动 git、编译器、driver、服务或负载：

```bash
python3 research/pr158-session-e-20261211/field_continuation.py \
  --repo "$GITHUB_WORKSPACE" \
  --output "$RUNNER_TEMP/field-followup-query-plan" \
  --panel query --plan-only
```

后续经协调的 CI 执行同一命令，去掉 `--plan-only`，每个面板使用不同的新 output，并传入 `rustup which --toolchain 1.100.0 cargo` 与 `rustup which --toolchain 1.100.0 rustc` 返回的真实路径。固定脚本总预算 3,120 秒（52 分钟），单 build 660 秒、link 180 秒、panel 900 秒；workflow 总超时为 55 分钟，给失败结果归档保留余量。总预算仍会限制剩余子进程时间；任何超时都是失败，不是 A/A 反例，不触发追加试验。

输出目录必须是源码目录外的全新路径。失败时只终止本脚本拥有的进程组，不删除原始文件、不复用目录、不自动重试。Workflow 应 `always()` 上传声明、`result.json`、配置/计划、`harness*`、source 和 build/driver 身份、Cargo JSON、全部 runs JSONL/stdout/stderr/histogram、命令 stdout/stderr、lineage 清单；可排除 `worktrees/`、`private-target/`、`dependency-cas/` 与重复 `deps/` 大文件。

本 wrapper 首次交付只有静态和三面板 `--plan-only` 检查；没有在本机编译或执行性能负载。是否发布和实际运行由主会话统一安排。
