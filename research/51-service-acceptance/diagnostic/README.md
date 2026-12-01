# 同请求调度与真实同步观察

固定服务 ELF 上的短诊断使用单独的 Sync 写连接和单个在途的带标签 GET。交替顺序为普通、跟踪、跟踪、普通。每个进程 96 个 GET、96 个已验证的独立写，使用 ext4 同步目录。普通服务、客户端及真实 fdatasync 合同均沿用原候选。观察额外时钟、系统调用和跟踪写入的成本，只将数据用于阶段归因。

同一 CLOCK_MONOTONIC 下，用客户端源端口、服务端 fd、epoll 槽位、线程号和键值标签匹配就绪返回、接收和发送。一条请求仅在各边界顺序可核对时进入分解。发送开始至 epoll 返回包含 TCP、尚未轮询时执行的其他工作及调度；epoll 返回至 recv 进入才是本次就绪批内可见的调度间隔；recv 返回至 send 进入包含协议解析、命令和回复编码；send 进入至客户端完成校验包含内核和客户端调度。返回后才检查的轮转预算仍为 250 µs。对真实 fdatasync 给出同线程与其他线程的区间交集，其他线程的重合本身不能证明等待。每臂样本过少，不作 P99.9 或产品排名。

从仓库根目录运行，数据目录须在 ext4 上，CPU 号按实际环境选择。

```sh
python3 research/51-service-acceptance/diagnostic/diagnose.py \
  --candidate bin/final --data-dir "$PWD" --out "$PWD/results/diagnostic" \
  --server-core 0 --probe-core 2 --writer-core 3
```
