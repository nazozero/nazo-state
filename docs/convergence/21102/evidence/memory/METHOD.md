# 21102 原生 Memory 配对与采用条件

基线为 `c0e4b1f21f1eb214c9b0a956e886fdca0f468d61`。工作量、数据集、输入 Vec 构造、预热、计时、原始报告和状态预言均继承自 21001 证据提交 `284f1bad` 所固定的原生 Memory 驱动。本轮仅增加运行时选择静态或动态入口，使同一源码的同一观察 ELF 能直接运行两者。比较包括 2 键替换、2 键删除、64 键删除，以及共用被改动路径的 64 键替换。

## 预先固定的判据

两个二键操作各自必须比旧动态入口实际减少每操作分配数，并同时获得更高的配对吞吐中位和更低的配对 CPU/操作中位。逐格复核新动态对旧动态的吞吐低于 0.95、CPU 或 RSS/PSS 高于 1.05、任何 P95/P99/P99.9 高于 1.10 的情形。64 键删除在旧、新两个版本中分别与本版本同 ELF 的静态 64 键事务比较，动态吞吐应高于静态且 CPU/操作应低于静态。64 键替换作新旧动态同合同回归检查。二键静态事务用于交代公开接口的实际差距。保留不利轮。普通和静态消费者的实际 .text 独立核对。正确性与实现复杂度仍须分别复核。

## 测量

每个进程初始化 1,024 个 usize/u64 键值，使用 16 个分片与默认 RandomState。单线程执行 4,096 次预热并将所有键恢复到初始值。替换每轮写入新的确定值。删除在每轮开始时所有键均存活，一轮删除全部活键，再在计时外重新填充。静态路径使用既有固定键事务，动态路径接收调用端新构建的拥有式 Vec。两种路径具有相同的键、值、逻辑修改、返回语义和最终状态校验。顺序遍历全部键，宽度 2 每个 sweep 含 512 次调用，宽度 64 含 16 次。每个进程逐键核对完整最终状态，删除还逐轮核对成功删除数。

每个 workload 的每种 observer 各 6 个独立交错区组。二键按旧动态、新动态、新静态连续执行，反向时倒序。64 键删除在旧动态之前另加入同 ELF 的旧静态。64 键替换只比较新旧动态。每项报告的直接对比在区组内相邻，两个先后顺序各 3 次。整个区组持有同一协作计时锁。运行时选择的同源码静态/动态共用一个可执行文件，带分配计数的观察使用独立 ELF。两源码的实际 ELF/源码/根 Cargo.lock/manifest 分别固定在 plan.json 和构建收据中。

未逐次计时的吞吐观测使用所有实际 sweep 经过时间之和，CPU 使用进程 CLOCK_PROCESS_CPUTIME_ID 差值之和。宽度 2 完成 1,048,576 个公开 API 调用，宽度 64 完成 131,072 个。另一逻辑 CPU 上的观察进程在 READY/DONE 及中间约每 5ms 读取同一 worker 的 smaps_rollup，RSS/PSS 为包括常驻数据、重填和最终键校验的采样峰值。计时与 CPU/操作排除重填。原始数据保留每次内存采样。

延迟观察进程对每个公开调用单独计时（包括构造动态输入 Vec），每个进程获得 131,072 次观测。保留原始纳秒取值及频数，按最近秩计算百分位。每项 P99.9 均通过该角色、该进程的 100,000 门槛。计数观察进程单独执行 8,192 次调用，统计 global allocator 的 alloc+alloc_zeroed、realloc、dealloc 与请求总字节。预热、重填、采样存储和结果格式化不进入计数。若分母为零，报告绝对值与差，不生成比值。各指标先在同轮计算指定分子 / 分母，再求六轮比值中位；文件还列原始六对、范围和不利次数。物理宿主独占及隐藏配额未验证。

普通读取/写入、静态二键事务和动态二入口三个精简 release 消费者从相同 consumer.rs 构建。实际 ELF 文件字节包含 debug level 1，GNU size -A 取实际 .text，objcopy 提取并散列同一节验证内容。全部消费者与计时工具独立。未运行网络服务。

## 复现

使用包含两份源码提交的本地仓库、Linux、Rust/Cargo 1.100.0、Python 3.11+、GNU size、objcopy 与 taskset。从本目录执行以下命令。将 `candidate_sha` 设为冻结的新候选 SHA。构建使用 Git 归档、项目根锁文件、无可选持久化功能以及 Rust 2024 release 配置。换绝对路径或链接器可改变 ELF 的调试信息及 SHA。复现时选择本机可用的两个 CPU。

```sh
repo=/path/to/nazo-state
build=$(mktemp -d)
out=$(mktemp -d)
python3 panel.py build --repo "$repo" --sha c0e4b1f21f1eb214c9b0a956e886fdca0f468d61 --arm baseline --build-root "$build" --out "$out"
python3 panel.py build --repo "$repo" --sha "$candidate_sha" --arm candidate --build-root "$build" --out "$out"
python3 panel.py measure --out "$out" --worker 0 --watcher 2
python3 reduce.py "$out"
python3 text_receipts.py "$out"
```
