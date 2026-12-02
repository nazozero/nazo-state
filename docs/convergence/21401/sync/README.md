# 原生 ext4 Sync 的两组定向控制

每组均为单调用者、16 个分片、2,048 次双键公开替换。原封使用 720036c5 里的 sync_cost.rs，与 #86 的业务和观察源码一致。两臂从同一初始 checkpoint 的独立拷贝启动。六对 AB/BA，固定 CPU、相同工作量、完整保留所有进程。每个进程在计时后立即检查 4,096 个值，再关闭重开逐值重复检查。所有文件验证 NZSTATE1 帧长度、反长和 CRC。CPU 和墙钟覆盖输入 Vec 的构造、事务和观察开销。RSS/PSS 为进程末态。每臂每轮 2,048 个样本，报告最近秩 P95/P99。

| 相对直接基线 | 吞吐 | CPU/op | RSS | PSS | P95 | P99 | alloc/op |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 75dc6a22，单行 sweep | 1.0313 | 0.9456 | 1.0026 | 1.0065 | 0.9844 | 0.9770 | 8 → 8 |
| 22eaa499，仅 owned 批次 | 1.0078 | 0.9019 | 1.0151 | 1.0272 | 1.0405 | 1.2413 | 8 → 4 |

两个面板独立，各 12 个新进程，每面板 24,576 次同步替换。四个分别报告的基线/候选臂都包含真实同步和完整重开。每面板 12 份 WAL 的全文件 SHA-256 各自一致。复用基线的已锁定可执行文件；两个面板分别新测基线。每对共享同一协作机时锁。物理宿主独占和底层掉电保证未知。单位时间样本少于深尾门槛，未报告 P99.9。

批次独立面板的 P99 六个比值为 1.043、0.902、1.439、1.467、0.827、2.062。四轮不利，其中三轮超过 1.10。该子集到此停止，未追加普通写格。两份原始 schema 都以 base、sweep 作为两个位置的名字。根目录第二位置的源码是 75dc6a22；batch-only/ 第二位置的源码是 22eaa499。各自 plan.json 按位置给出完整 source 和实测 ELF SHA，每条带校验的 stdout 都联到该 ELF。两个源码、构建路径、账本与 SHA 逐一核对，不将相同的列名当作同一对象。

从本目录离线复算并比较原始纳秒样本。

```sh
python3 control.py verify .
PYTHONDONTWRITEBYTECODE=1 python3 batch_control.py verify batch-only
```

复现需要带历史 Git 对象的仓库、Rust 1.100.0 / Edition 2024、锁定依赖缓存、一个允许的逻辑 CPU 和可写 ext4。build.sh 的两个 slot 分别使用独立目标目录。实测时第二组复用第一组基线二进制；重新构建时可以从同一目录复用该文件，并核对 SHA。

```sh
repo=/path/to/repo
scratch=$(mktemp -d)
bash build.sh "$repo" "$scratch/sweep-build"
python3 control.py run "$scratch/sweep" --build "$scratch/sweep-build" --ext4 "$ext4dir" --cpu "$cpu"
bash build.sh "$repo" "$scratch/batch-build" 22eaa49923faa7a34523a95a8ee98c4964da17a1
python3 batch_control.py run "$scratch/batch" --build "$scratch/batch-build" --ext4 "$ext4dir" --cpu "$cpu"
```
