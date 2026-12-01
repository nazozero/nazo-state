# #75 独立 RESP2 服务候选

生产核心参照 af3f425c13d345e168eddb91dec60ee53baee237，继承 #75 的 935e64f96a953401197db04cac0bb3d5e3f98419。此 crate 独立构建，使用现有公开 Store/DurableStore API。Rust 1.100.0、Edition 2024。对照固定官方 Redis 8.12.0（215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2）与 Valkey 9.2.1（d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef）。本轮新研究仅限实际服务路径。

[研究 Checkpoint](CHECKPOINT.md) · [汇总](RESULTS.md) · [逐轮与正确性凭据](evidence/) · [Issue #75](https://github.com/nazozero/nazo-state/issues/75)

## 执行路径

一个 Linux poll 循环读非阻塞 socket。RESP2 解码器记录帧游标和参数范围，只按需继续解析，参数借用接收缓冲。普通 GET 借用 Store 值并直接形成可发送字节，释放 core guard 早于 socket 发送。SET 复制一份键值交予原生所有权。当前不通过跨请求引用持有值，也没有给嵌入式增加协议字段、线程、分配或特性开销。普通内存请求及严格 Sync 请求使用不同的泛型实例。

一次事件仅处理已读完的帧，最多 64 个命令或累积 32 KiB 回复（加入当前完整回复后检查），随后尝试发送。回包未完全进入 TCP 时暂停读取与执行该连接，仅等待可写；其它连接按原顺序独立运行。partial write 使用偏移续写。空闲、分段、半关闭、协议错误、断开及部分帧 timeout 的处理分别由状态决定。帧达到一条限制后回复错误并关闭。未完成帧或无发送进度 10 s 会关闭连接。

上限是每个参数 512 KiB、每帧 1 MiB+4 KiB、最多 64 个参数；单连接的逻辑待发上界是 32 KiB 加一个完整最大值回复和头尾。活动连接参数为 1–512，超出立即关闭。复用 Vec 可能保留此前容量。Linux socket 缓冲由系统管理，RSS/PSS 只统计用户态进程内存。连接预算是网络资源边界，KV 数据集独立，由接入方选择容量。支持的面仅监听 loopback。

内存在现有 RandomState 下使用 64 分片。每 50 ms 通过公开 sweep 访问 8 个分片，过期可见性由引擎查找决定。TTL 元数据查询通过现有 update + Keep，因公开 API 只借用值，查询会准备一个拥有的键。GETEX 在同一 core 调用内返回旧值并提交期限，没有把读后自然到期与第二笔修改拼成一次操作。这个路径需要保留值所有权并在提交时复制。只在同一事件循环内读取条件到期元数据，没有另建期限索引。

可选目录启用现有 DurableStore，成功回复在对应核心调用成功之后。服务保持核心的同步后发布、WAL 校验、错误处理及重开合同；ACK 未送达和 ACK 失败仍可能与已发布状态同时存在。一条文件同步会阻塞本实例的单命令执行线程，当前候选未覆盖需要并行同步的服务部署。Redis/Valkey Sync 对照使用 appendfsync always，测客户端 ACK 与进程重开；二者内部内存发布顺序仍按各自引擎解释。

对照网络源码采用已有源码收据的相同固定提交。Redis 的待写队列和 writev、Valkey 的待写队列/可写 handler 展现了成熟的按连接顺序积攒输出。此候选采用可确定的完整帧边界和小批写，避免等待更多请求。配置很多空连接且短命令很密集时，当前 poll 扫描的成本尚未消融。协议语法、命令说明和官方网络实现见 [RESP 规范](https://redis.io/docs/latest/develop/reference/protocol-spec/)、[Redis SET](https://redis.io/docs/latest/commands/set/)、[Redis 网络](https://github.com/redis/redis/blob/215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2/src/networking.c#L2718)、[Valkey 网络](https://github.com/valkey-io/valkey/blob/d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef/src/networking.c#L3164)。

## 兼容范围和实测

动态二进制键值（允许空串），RESP2 数组/bulk 请求。实现 PING/ECHO、GET/SET（NX、XX、GET、EX、PX、EXAT、PXAT、KEEPTTL）、GETSET/GETDEL/GETEX、SETEX/PSETEX、STRLEN、单键 DEL、多参数 EXISTS、INCR/DECR 及 BY、TTL/PTTL/PERSIST、EXPIRE/PEXPIRE/EXPIREAT/PEXPIREAT（NX、XX、GT、LT）。客户端初始化支持 CLIENT SETINFO、SELECT 0，连接退出支持 QUIT。支持独立命令的 Pipeline。错误差分校验错误类别、已执行顺序和状态，允许错误文本差异。TTL 数值比较容许实际时钟经过。

这是一台单库研究候选。RESP3、通用多键写、事务、集群、权限、TLS、配置管理、数据类型扩展和后台压缩接口仍属后续接入范围。当前性能只覆盖对应命令与配置。Redis/Valkey 的连接输出超限允许断开，候选暂停同连接并在无进度时关闭，慢连接测试验证候选自己的明确合同。

## 复现

在含有本检查点的研究分支执行。Linux、Python 3.11+。对照源码使用上述固定提交，各自执行 make -j4 BUILD_TLS=no，保留默认 jemalloc。以前一阶段准备的闭环 ELF 复用 #71 的同源客户端，也可用下方命令重建。绝对路径变化可能改变 ELF 摘要。

~~~sh
repo=$PWD
d=$repo/research/75-service
prev=$repo/research/75-direct-replacement
rustup toolchain install 1.100.0 --profile minimal
cargo +1.100.0 build --locked --release --manifest-path "$d/Cargo.toml" --features bench
b=$d/target/release
git clone https://github.com/redis/redis.git /tmp/nazo76-redis
git -C /tmp/nazo76-redis checkout --detach 215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2
make -C /tmp/nazo76-redis -j4 BUILD_TLS=no
git clone https://github.com/valkey-io/valkey.git /tmp/nazo76-valkey
git -C /tmp/nazo76-valkey checkout --detach d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef
make -C /tmp/nazo76-valkey -j4 BUILD_TLS=no
r=/tmp/nazo76-redis/src
v=/tmp/nazo76-valkey/src

mkdir /tmp/nazo76-client-src
git archive af3f425c13d345e168eddb91dec60ee53baee237 | tar -xf - -C /tmp/nazo76-client-src
acc=/tmp/nazo76-client-src/acceptance
mkdir "$acc/interfaces"
cp "$prev/client/iface.rs" "$acc/interfaces/main.rs"
cp "$prev/client/"{adapter.rs,wire.rs} "$acc/interfaces/"
printf '\n[[bin]]\nname = "interfaces"\npath = "interfaces/main.rs"\n' >> "$acc/Cargo.toml"
cargo +1.100.0 build --locked --release --manifest-path "$acc/Cargo.toml" --bin interfaces

python3 -m venv /tmp/nazo76-venv
. /tmp/nazo76-venv/bin/activate
python -m pip install --require-hashes -r "$d/requirements.txt"
export PYTHONPATH="$prev"
python "$d/check76.py" --nazo "$b/nazo-service-research" --redis "$r/redis-server" --valkey "$v/valkey-server" --cli "$r/redis-cli" --cores 254,256,258
python "$d/timeout76.py" --nazo "$b/nazo-service-research" --core 253
taskset -c 256 python "$d/sync76.py" --nazo "$b/nazo-service-research" --redis "$r/redis-server" --valkey "$v/valkey-server" --core 253 --output /tmp/sync76.jsonl

# A 站用完整面板。B 站改为四客户端 254,256,258,260，服务 253，生产者 255，并对 open/closed 加 --short。
args=(--nazo "$b/nazo-service-research" --redis "$r/redis-server" --valkey "$v/valkey-server" --client "$acc/target/release/interfaces" --load "$b/service-load" --cores 362,364,366,368 --server-core 361 --producer 363)
python "$d/bench76.py" "${args[@]}" --panel closed --output /tmp/closed76-a.jsonl
python "$d/bench76.py" "${args[@]}" --panel open --output /tmp/open76-a.jsonl
# B 站在对应 CPU 参数下再执行 --panel long --output /tmp/long76-b.jsonl --short。
cd "$d"
sha256sum -c SHA256SUMS
python summary76.py evidence
~~~

闭环采用固定工作量、三轮顺序均衡配对，绝对吞吐和 CPU 的无逐笔计时结果与独立延迟轮分开。开放负载每个连接有一条有界 FIFO，由独立生产者按固定计划送达；计数满队列拒绝、固定截止已完成和随后排空。应用层延迟分别记录生产者迟到、用户队列、编码与 TCP 请求段。TCP 请求段包括 socket、事件循环等待、核心调用与回复，当前无纯引擎服务时间或网卡归因。CPU 含客户端、开环生产者与服务端，服务 CPU 核数独立；进程 RSS/PSS 采样含工具缓冲。每轮核验所有 8,192 键。两台 guest 相同 CPU 型号及 8 CPU 配额，生产者与一条客户端线程共用 guest SMT 同胞；六个逻辑 CPU 的许可、实际绑核和响应数据见 manifest。输入限额、128 连接预算、单服务 CPU、四个负载 socket 与工作量固定。
