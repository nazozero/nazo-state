# 局部有界持久化与见证成本

[#74](https://github.com/nazozero/nazo-state/issues/74) 的第二轮。基线 [af3f425](https://github.com/nazozero/nazo-state/commit/af3f425c13d345e168eddb91dec60ee53baee237)。继承 [第一轮影子结果](https://github.com/nazozero/nazo-state/blob/2ed207f47f234e4d9ef1b845cc635e3f0ce0d6e6/research/74-physical-cost/evidence/RESULTS.md)、[S 的对象回收证据](https://github.com/nazozero/nazo-state/tree/e9efe9afc05a3604e911b019ef04ead7453c407e/research/49-state-publication) 和 [S 的可区分性反例](https://github.com/nazozero/nazo-state/issues/49#issuecomment-7306367762)。

## 三个下界

1. **确认。** 应答前必须跨越能保存完整事务决定的持久边界。一次边界可以覆盖任意已经就绪且语义相容的多笔。多键的各个最新版必须都出自完整决定。保证覆盖整个事务的原子写单元可以兼任见证。没有这个设备合同，本候选先同步完整记录，再写并同步一条局部见证。两次是本实现的开销。
2. **丢失。** 只对仍然存在的文件或记录做校验，无法验证应当存在的末端记录。测试生成 A（事务已经应答，最后见证整个归零）和 B（同一事务只写数据，没写见证），再逐字节比较重开使用的文件。两者相同且都会恢复旧值。固定文件名、预写满长度和连续前缀能验证整文件缺失、截短和中间空洞。要检测整个已确认尾见证被抹除，需要另一个仍可信的高水位、成员见证或故障域保证。若同一故障能把所有证据一起回滚，增加同域副本也不能提供无条件检测。
3. **寻址。** 对动态键和无可信定位信息的独立对象，任一尚未检查的对象都可能决定目标键的最后值或删除，最坏情况下必须遍历全部。确定的分区文件名只定位文件。按 key 做地址映射仍需全键校验、冲突处理、扩容、原子多键决定和稳定的映射信息。这个实现限制历史窗口，读取期由快照恢复原生类型，至少要加载全部 live bytes，再读见证窗口和当前有效帧。

任意 Rust 值仍用固定类型与 Serde/Postcard 编码存盘。重开必须使用同一编码和 schema。用另一种可解码类型打开可能产生不同的值，CRC 只验证字节。内存读取路径仍借用原生值，整笔成功后按原分片锁顺序发布。分配、队列、共享元数据和设备 flush 均计入测量。

## 候选

- 一笔事务编码为一条完整记录。按第一个变更键和默认安全哈希路由到分区。连续写的数据和见证分别占两个固定命名的 inode。预初始化真实填充并同步数据和见证区。可切换首次创建不预写满，以同一 ELF 做对照。
- 同分区调用者在一个同步正在进行时自然形成下一批。数据文件的记录头为 16 B。每批写 32 B 见证，含 epoch、连续范围及两项 CRC。一个分区的见证无需等待其他分区。共享 CPU 原子序号仍用于恢复冲突事务的顺序。在按序获取的原分片锁内取得序号，包含前置读依赖的事务不会越过其前序更新。
- 当前 epoch 正常提交没有 rename 或目录同步。文件系统日志、分配器、块队列和 flush 仍可共享。不同 inode 的完成时间可重叠。无物理隔离或块层观测时，只能测到这种重叠。
- 空间按每分区字节和见证数设上限。超限在发布前返回 WouldBlock，回调只调用一次。回收时按原锁顺序锁住所有分片，序列化一次 live state，同步临时快照，原子 rename 并同步目录，再复用旧 epoch 区域。稳态根串行因而移到了低频全局回收，旧空间在 checkpoint 后仍占用。磁盘上界依赖显式区段几何和当前 live state。峰值包含新旧快照并存。
- 重开逐个核验固定文件及见证前缀，只读取见证覆盖的有效数据。将可读的完整未应答提交同步并恢复。带坏 CRC 的完整见证、可见的中间空洞与已见证数据损坏起错封闭。齐长预写满区的非零撕裂见证也错误封闭，属于可用性代价。全末尾见证丢失保留上述反例。在确认合同下发生 I/O 错误会全局 poison，重开后恢复确定状态。它保留已成功的独立提交，尚未返回的其他分区可收到错误。

共享和恢复的下一项最小研究应同时记两笔账。第一笔是同一已有 WAL 采用初始化并可复用的区段后，在不增加每批持久边界时还有多少收益。第二笔是将局部见证最高确认点放在独立故障域时增加的写、读、回收和同步。带有两个可验证位置的本地高水位可降低见证发现成本；跨键全量重建仍需要全量 live state 和未压缩历史。

[Linux 文件及目录同步](https://man7.org/linux/man-pages/man2/fsync.2.html) · [预分配接口](https://man7.org/linux/man-pages/man2/fallocate.2.html) · [Linux 原子写资格](https://docs.kernel.org/filesystems/ext4/atomic_writes.html) · [SQLite Journal/Synchronous](https://www.sqlite.org/pragma.html)

## 复现

Rust 1.100.0、Edition 2024、--release、ThinLTO、一个 codegen unit、锁定依赖。生产 Store 来源于基线，研究专用 build.rs 注入 f65cb176 的事务错误释放顺序，生产文件未改动。通用 K、V 接口复制基线 durable.rs，只换提交层。基线 acceptance/versions.json 固定官方版本与构建参数。按 [#71](https://github.com/nazozero/nazo-state/issues/71) 准备 Redis/Valkey，默认 references/{redis,valkey}-source/src 下已构建官方服务器。设 NAZO_REFERENCE_ROOT 可以改变 references 的父目录。当前 CPU 列表以及 XFS 卷由固定的 CNB 环境确定。执行前核对路径和配额。

```sh
D=/workspace/nazo-local-durability-repro
SITE=1
mkdir -p "$D"
git worktree add --detach "$D/src" <本研究提交>
P="$D/src/research/74-local-durability"
cp "$P"/*.py "$P"/*.c "$D/"
cd "$D"
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 test --release --locked --manifest-path "$P/Cargo.toml" --target-dir "$D/target" --lib -- --test-threads=1
flock /tmp/nazo-state-round5-timing.lock cargo +1.100.0 build --release --locked --manifest-path "$P/Cargo.toml" --target-dir "$D/target" --bins
ROOT="$D/control-io"
if [ "$SITE" = 1 ]; then
  VOLUME=$(docker volume inspect nazo-persist-causal-20261201 --format '{{.Mountpoint}}')
  ROOT="$VOLUME/nazo-local-durability"
fi
mkdir -p "$ROOT"
python3 -u control.py "$SITE"
python3 -u campaign.py "$SITE" paired
python3 -u campaign.py "$SITE" tails
python3 -u extra.py "$SITE" "$ROOT"
python3 -u frontier.py "$SITE" "$ROOT"
python3 -u recovery.py "$SITE" "$ROOT"
cc -O2 -fPIC -shared -o fault.so fault.c -ldl
python3 -u fault_run.py "$SITE" "$ROOT"
cc -O2 -fPIC -shared -o ioprobe.so ioprobe.c -ldl
python3 -u ioprobe.py "$SITE" "$ROOT"
python3 -u trace.py "$SITE" "$ROOT"
```

应用和设备对照独立执行。XFS 只用于 site 1，site 2 是已有 overlay。使用新的输出和数据库目录。独立环境需要调整 pin 和数据根路径，保留实测 mount、设备、内核及错误报告。临时 XFS 跑分与 Linux 挂载共享设备资源。原始直方图留在执行端，逐轮最小投影以及原始 JSON 哈希在 evidence 下。复算用 python3 analyze.py。
