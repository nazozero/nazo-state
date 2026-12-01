# C 下一代原生定向验证

基线固定 ce9613752e4dcde5eaca050302e612e53300a7e2，继承阶段验收四调用者 4 KiB Sync 覆盖写的 Nazo / Kevy 吞吐 0.636×。本轮仅验证该接口及一处可消除的原生表示成本。生产 src/ 字节逐个绑定，与冻结源码一致。

四调用者同步组使用相同 1,024 键、原来公开 API、原 WAL 合同以及原 4 KiB 交替值和逐键核对。原生 Memory 组使用 65,536 键、64B、默认安全哈希与 256 分片。Vec 和新类型同 ELF，在相同的预注册轮次用各自的公开 API 表示，方向性以配对数据判断。默认 safe RandomState 每个独立进程正常产生新 salt。配置、CPU allowlist、所有原始轮次与样本人数记录在计划。

## 源码和实证边界

- Nazo [DurableStore](https://github.com/nazozero/nazo-state/blob/ce9613752e4dcde5eaca050302e612e53300a7e2/src/durable.rs) 在分片写锁内完成持久化前的普通变更编码，生成拥有所有权的 Postcard 字节缓冲。[Committer](https://github.com/nazozero/nazo-state/blob/ce9613752e4dcde5eaca050302e612e53300a7e2/src/commit.rs) 可自然合并已等待的 ticket，单 WAL 顺序写。每个 [Journal](https://github.com/nazozero/nazo-state/blob/ce9613752e4dcde5eaca050302e612e53300a7e2/src/journal.rs) 帧有独立 20B 头、长度反码、CRC。原实现每帧分别写头与 payload，一批一次同步，再允许对应调用按原合同发布。
- 官方 [Kevy 7.0](https://github.com/goliajp/kevy/tree/e756b61f68c90f889757914eed4ebe608e1ea0dd) 嵌入式 set 持分片写锁，先将值复制入本分片的状态，再从借用的 argv 按段生成 RESP AOF 与 CRC；分片有独立 AOF，Always 普通 SET 刷新并等待该分片文件同步。Always 路径关闭 mapped/stage。锁在成功返回前释放，所以成功可见性和实际同步可比较；磁盘错误发生时先改驻留状态和 Nazo 的原发布/失败合同不同。跨分片原子恢复也未对齐。
- Kevy 从 256 改成 1 分片的对照共改变锁及文件并行；结果确定这组接口的并行收益边界，无法把两项成本各分一份。进程内多个 fdatasync 调用窗口重叠表示可同时等待，不能证明 SSD 内部执行不同命令并行。
- [PR #55](https://github.com/nazozero/nazo-state/pull/55) 已证已有帧的 writev 和无 TTL 取钟优化降低调用次数；原四调用者 4 KiB 吞吐却下降 2.33%。本轮不重测该候选。
- 内存普通读取的源码只有安全哈希、查找及守卫内借用，未调用持久编码。命中无 TTL 时不读 expiry 时钟；替换已命中索引重用同一索引，替换值的析构由调用者正常支付。本轮给应用一个现成的原生定长表示 [u8; 64] 作为可检验的去分配对照。值/记录尺寸改变，吞吐并非单条 malloc 成本。
- 字节持久表示对照保留同一拥有所有权的 Vec，将 Serialize 从逐个 u8 改为 serialize_bytes。该方法在锁定 Postcard 格式下生成相同的长度和字节。在八档真实公开写入 fixture 上逐字节比较 WAL，并使用两种类型交叉重开。候选代码只是可显式选择的值表示，不引入运行时 TypeId 分支、额外索引、WAL 格式或默认生产改动。泛型 Serialize 调用序列及其失败仍按原合同。

## 复现

以阶段验收 RTE 的 /workspace/nazo-stage83-native 为依赖，使用同一份 Rust 1.100.0 工具链、验收依赖缓存和原始验收 ELF。另一容器适配目录、GNU libc 和允许 CPU 后重新冻结计划。只有探针使用 glibc 私有 allocator 符号，普通数据完全不加载探针。总 CPU 范围相同，无法从容器推断物理核独占。C 计数诊断的测量窗口从实际 release barrier 之前到所有计时操作汇合之后，排除设置、预热与重开。同一计数区间统计真实 write/writev/fdatasync/fsync、malloc/free/realloc/calloc 和同步文件号。同步持续时间是线程调用墙钟总和，包含调度。诊断数据单独保存。

~~~sh
d=/workspace/nazo-c-next-native
cd "$d"
bash build.sh
older=/workspace/nazo-stage83-native
export CARGO_HOME="$older/cargo" RUSTUP_HOME="$older/rustup" PATH="$older/cargo/bin:$PATH"
{
  rustc +1.100.0 -vV
  cargo +1.100.0 -V
  uname -a
  taskset -pc $$
  findmnt -T "$d" -n -o TARGET,FSTYPE
  sha256sum source/Cargo.lock source/acceptance/Cargo.lock
  git -C source status --short
} > toolchain.txt
python3 run.py freeze "$d/measure"
python3 run.py run "$d/measure" > measure-progress.log
python3 run.py table "$d/measure"
~~~

Sync 四调用者独立 5 重复，吞吐 1 秒、逐笔计时 2.5 秒，不混合两种窗口。单调用者容量控制 3 重复。Memory 两单元各 5 重复。所有窗口 0.25 秒预热并逐键校验。关闭、重开及全值验证均在时序测量窗口之外。观察指标另含进程生命周期 CPU 和墙钟，包含生成数据、预填充、预热、收尾、干净重开/验证与临时目录清理。RSS/PSS 是整个进程的正采样峰值及相应端点。P99.9 按单进程、单角色的 ≥100,000 观察门槛，Sync 短窗不足时保留 null。没有用诊断计时替代生产数据。

完整原始 stdout、stderr、HDR 和每次 attempt/receipt 保留在测量容器 measure/runs 下。封存仅包括计划、逐轮校验投影、配对摘要、环境、工具链与可复现源码；不传输二进制或原始日志集合。

