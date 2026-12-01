# 同一服务 ELF 的物理页回收对照

在第二个 Linux 环境复用 #82 的 x86-64 服务 ELF。三个实验组分别使用原进程、被动 glibc 观测、相同观测加一次显式 `malloc_trim(0)`。每轮每组启动干净进程，按三种顺序轮换。实际身份、CPU、执行顺序在 [plan.json](fixed-r2/plan.json)。Linux 5.4.241，EPYC 9K65，Debian glibc 2.41，GCC 14.2.0。服务绑 CPU 253，客户端避开该 CPU。16 个分片、默认安全哈希、4 条 TCP 连接、每连接在途 1 条 DEL。

各进程预填相同的 208,192 个 16B 键及逐字节确定的 64B 值。预热 4,096 条双键删除，再测 100,000 条。每条收到了删除 2 个键的回复。全量 GET 核对空状态，静置 1 秒，执行组内对照，再写回全量数据并抽核原值。快照与全量核对均在阶段边界。最后由原启动器停止服务并确认 PID 消失。

| 阶段，PSS 中位 MiB | 原进程 | 被动观测 | 单次 trim |
|---|---:|---:|---:|
| 预填完成 | 41.476 | 41.503 | 41.495 |
| 全删完成 | 41.522 | 41.550 | 41.542 |
| 核对所有键不存在，静置 1 秒 | 41.522 | 41.550 | 41.542 |
| 干预之后，仍为空库 | 41.522 | 41.550 | 20.319 |
| 全量复填 | 42.487 | 42.515 | 42.507 |

三次干预各释放 21.230、21.223、21.223 MiB PSS，两个对照组各变化 0。显式干预含测量的线程 CPU 中位 1.031 ms。复填的服务线程 CPU 在 trim 组为 70.09、81.62、72.34 ms，被动组为 64.71、63.92、70.08 ms。三轮支持空库可回收页和复填成本的判定，不能据此选择生产触发阈值。

被动组预填、删半、全删的 glibc arena 在用字节中位分别为 22.293、10.783、0.102 MiB，空闲字节为 0.039、11.670、22.351 MiB，独立 mmap 空间为 18.5 MiB。各列独立取中位。批量核对 NIL 后在用字节回升到 1.071 MiB，不能把该核对阶段计为删除操作的空间。arena 字节与独立 mmap 字节是分配器统计；驻留页另由 smaps 观测。两个来源的数值不能直接相加。被动 mallinfo2 在删半及全删后的线程 CPU 中位分别达 10.65 和 22.60 ms，不适合在线逐笔采样。这组实验不用于服务延迟排名。

## 复现

从本研究分支运行。沿用 #82 的 Rust 1.100.0 release 构建与 #79、#80 的启动助手。如下命令适用于可使用 CPU 253 的 glibc Linux 环境；另一 CPU 集上可在启动 Python 前调整导入的 `common.t.CORE` 并记录新编号。每次使用新的输出目录。测量不需要 root 或向连接中的客户端发送调试命令。

```sh
repo=$PWD
tmp=$(mktemp -d)
mkdir -p "$tmp/nazo-multi-kv-20901" "$tmp/nazo-cli-pipe-20801" "$tmp/src"
git show 9725175a:research/multi-kv/clients/common.py > "$tmp/nazo-multi-kv-20901/common.py"
git show bbdb8121:research/cli-pipe/clients/official-pipe.py > "$tmp/nazo-cli-pipe-20801/official-pipe.py"
python3 -m venv "$tmp/env"
"$tmp/env/bin/pip" install redis==6.4.0
git archive 726dd6b3 | tar -x -C "$tmp/src"
(cd "$tmp/src" && cargo +1.100.0 build --release --locked -p nazo-state-server)
probe=$repo/research/del-lifecycle/glibc
gcc -O2 -shared -fPIC -Wall -Wextra -Werror "$probe/heap_probe.c" -ldl -o "$tmp/heap-probe.so"
PYTHONPATH="$tmp/nazo-multi-kv-20901" "$tmp/env/bin/python" "$probe/run.py" \
  --server "$tmp/src/target/release/nazo-state-server" --probe "$tmp/heap-probe.so" --out "$tmp/fixed-r2"
python3 "$probe/summarize.py"
```

最后一行默认核对此提交的收据。将摘要脚本放到新生成的 `fixed-r2` 的同级即可核对复验。首次搭建时 preload 的排他创建标志使 taskset 与实际 ELF 争用同一临时收据文件。修复该实验助手后重新运行了整个九进程组；此处只统计完整组。每个进程使用独立临时目录，控制请求在单线程 reactor 的 epoll 边界处理。
