# MSET 与多键 DEL 的原生写入边界

基线 87f0b5067c5d2fd50e8346ae33754f692fdf8cb9。现有 const N 事务可在协议归并重复键后，通过精确分派完整覆盖运行时参数。完整分派实测增加大量代码。目前没有找到只用现有公开方法、同时保持完整语义及原工作范围的低成本捷径。

[RESP 参数上限](https://github.com/nazozero/nazo-state/blob/87f0b5067c5d2fd50e8346ae33754f692fdf8cb9/crates/nazo-state-server/src/resp.rs#L1)是 64 个位置，含命令名。因此 MSET 最多 31 对，多键 DEL 最多 63 键，仍受单项和整帧限制。

- [Memory::transaction](https://github.com/nazozero/nazo-state/blob/87f0b5067c5d2fd50e8346ae33754f692fdf8cb9/src/store.rs#L571) 和 [DurableStore::transaction](https://github.com/nazozero/nazo-state/blob/87f0b5067c5d2fd50e8346ae33754f692fdf8cb9/src/durable.rs#L289) 接收拥有所有权的 [K; N]。哈希后拒绝相等重复键，随后按分片排序取写锁，使用同一个受保护时刻获取输入视图。Sync 将整批绑定到同一 Postcard 记录，通过一张 durable ticket 同步，再发布整批。重复输入在两个当前公共 API 都实测抑制 callback。
- 协议层应在执行前按完整二进制键归并。MSET 末值胜出，各键清除 TTL。DEL 每个相异的请求键最多计一次，计数需在事务对同一时刻的观察中完成。
- [现有 DEL](https://github.com/nazozero/nazo-state/blob/87f0b5067c5d2fd50e8346ae33754f692fdf8cb9/crates/nazo-state-server/src/engine.rs#L451) 调用 take。Memory take 移除物理条目，只有 live 值计数。Sync [remove](https://github.com/nazozero/nazo-state/blob/87f0b5067c5d2fd50e8346ae33754f692fdf8cb9/src/durable.rs#L283) 对缺失及过期键也构造 Delete。应该保留相同规则，对所有相异请求键产生 Delete，同时只计活键。
- 单 reactor 会隐藏循环内两个内存状态之间的 TCP 调度点，但无法把多个 WAL 帧变成一条原子记录，也无法让多次 live 检查共用一个观察时刻。read_many_dyn 不授予写权限，回调重入不受支持。
- 用 Keep 补齐大 N 可以表达结果，但重复键不能填充，也不存在能排除所有真实二进制键的公开 sentinel。相异占位键引入额外的哈希、查表、取锁和 TTL 观察。用私有标记枚举代替实际键会改变持久键表示。N 的几何分档仅缩小这种额外工作。

## 实际故障见证

每个 case 源于已同步的 a=old-a、b=old-b。fixture 用最小合法 MSET a new-a b new-b 和 DEL a b 形状，在现有后端真实执行 DurableStore::insert/remove 或两键事务。没有向生产加入网络命令。

| 操作 | 循环在第 2 帧首个写发生 ENOSPC | 循环首键成功后真实 SIGKILL | 单事务帧只有头，payload 写 ENOSPC |
|---|---|---|---|
| MSET | new-a, old-b | new-a, old-b | old-a, old-b |
| DEL | missing, old-b | missing, old-b | old-a, old-b |

表中是重开后的全值。ENOSPC 探针只拒绝该实际 state.wal 的指定写调用。循环实际同步一次，留下一帧持久前半。SIGKILL 发生在首个公开 API 已返回，而第二次写尚未调用之间，命令无 ACK。原子路径写真正帧头后 payload 返回 ENOSPC，重开只截断 20 B 未完成尾部。阳性控制中，循环两帧两次同步，原子一帧一次同步，全部最终值正确。未尝试磁盘掉电。其他已同步后报告失败的情况仍符合原有“不确定但不允许部分事务”的合同。

过期边界另有两项实测。一个已经过期、仍然驻留的键对两种 callback 都返回计数 0。Keep 保留 resident_len=1 且 WAL 只有旧 Put。Delete 使 resident_len=0 并增加真实持久 Delete 帧。当前时钟下两者重开都不可读。时钟大步回拨后旧 Put 可能重新可见属于现有文档边界，本组未修改时钟，只测得影响这种恢复可能性的日志差异。

## 实际 release 体积

在 Linux x86_64 Docker 和 Rust 1.100.0、Edition 2024、Cargo.lock、仓库 release thin-LTO/单 codegen unit 下，用同一小驱动生成 exact-N 分派。两种 store 后端均实际链接，操作与参数取自运行时输入。每个可达 arity 在两个后端执行事务，MSET 限 31 对，DEL 覆盖至 63 键。put 与 del 使用同一实例中的运行时分支，Delete 路径保留墓碑。

| 实际实例范围（每后端） | ELF .text B | strip 后 ELF B |
|---|---:|---:|
| 1 | 315,742 | 439,400 |
| 1…31 | 1,180,494 | 1,328,944 |
| 1…63 | 2,253,150 | 2,426,192 |

全范围比单 arity 增加 1,937,408 B 的 .text。只是可执行对照的实物尺寸，服务的调用者、网络解析、LTO 边界与其他支撑代码不同。符号计数包括冷分区和编译器变体，不把它当独立实例数量。此组没有测网络时延。

完整容量值得评估窄的有界运行时原子写入入口。保留同一批键的锁顺序、单次活性观察、完整事务帧、失败后不发布和守卫释放后析构。这不要求扩大到通用回调事务，生产源码在本审查未改动。

## 复现

容器需 Linux x86_64、Rust 1.100.0、Python 3、GCC/binutils 和已缓存的锁定依赖。环境缺缓存时先在基线 checkout cargo fetch --locked。使用全新的 /tmp/mkv87-final。

~~~powershell
$box='nazo-c78-core'
$fixtures='research/multi-kv/write-boundary'
$archive=Join-Path ([IO.Path]::GetTempPath()) 'nazo-mkv87-base.tar'
git archive --output="$archive" 87f0b5067c5d2fd50e8346ae33754f692fdf8cb9
docker exec $box mkdir -p /tmp/mkv87-final
docker cp "$archive" ($box+':/tmp/mkv87-final/base.tar')
foreach ($n in @('fault.rs','fault.c','verify.py','gen_dispatch.py','run.sh')) {
    docker cp "$fixtures/$n" ($box+':/tmp/mkv87-final/'+$n)
}
docker exec $box bash /tmp/mkv87-final/run.sh
~~~

[evidence](evidence) 含源码和锁身份、实际 ELF 摘要、段尺寸、运行覆盖与逐故障前后帧结果。容器保留原始 fixture 与 ELF，工作区仅保留紧凑收据。

