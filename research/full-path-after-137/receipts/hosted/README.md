# 托管验收原件

本目录按运行阶段保留 GitHub 发出的原始 ZIP、所有成员的 SHA-256 和每个作业的正式状态。索引记录工作流提交、运行号、Artifact ID、官方 ZIP 的大小和 SHA-256。每个性能面板内部还保留实际测量的 revision.txt。[完整索引](index.json)

|目录|运行|归档内容|
|---|---|---|
|stage-1|[47849851210](https://github.com/nazozero/nazo-state/actions/runs/47849851210)|第一版候选的九个面板|
|stage-2|[47851225618](https://github.com/nazozero/nazo-state/actions/runs/47851225618)|中间候选的十一个面板，包括随后发现空闲内存回退的版本|
|frozen|[47852324070](https://github.com/nazozero/nazo-state/actions/runs/47852324070)|dbfa8000 的十一个面板与 Linux ARM 测试状态，原 macOS 作业取消|
|arrival-repeats|[47855269292](https://github.com/nazozero/nazo-state/actions/runs/47855269292)|固定到 dbfa8000 的两台主机，每笔时间戳均可还原|
|correctness|[47852323983](https://github.com/nazozero/nazo-state/actions/runs/47852323983)|冻结版标准正确性工作流及目录同步故障原件|
|native-intel|[47857135953](https://github.com/nazozero/nazo-state/actions/runs/47857135953)|macOS Intel 独立运行，实际测试 dbfa8000|

从有读取权限的 GitHub 环境运行 `python3 research/full-path-after-137/archive_hosted.py /tmp/nazo-official` 可从官方元数据和 ZIP 重新核对。原文件已随仓库保存，远端 Actions 保留期限不影响读取。下例在仓库根目录独立核对本地归档。

```python
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile

root = Path("research/full-path-after-137/receipts/hosted")
for stage, run in json.loads((root / "index.json").read_text()).items():
    for name, item in run["artifacts"].items():
        path = root / stage / (name + ".zip")
        assert path.stat().st_size == item["zip_bytes"]
        assert hashlib.sha256(path.read_bytes()).hexdigest() == item["sha256"]
        with ZipFile(path) as archive:
            actual = {i.filename: hashlib.sha256(archive.read(i)).hexdigest()
                      for i in archive.infolist() if not i.is_dir()}
        assert actual == item["members"]
```

## 接管后新增的官方原件

| 目录 | 对象与内容 |
|---|---|
| [isolated](isolated/) | 首轮冻结的类型化与数值、WAL 四臂与相同 ELF 对照、TCP 接收试验 |
| [sync-replies](sync-replies/) | 锁交接回复列表、帧释放边界与插桩计数 |
| [frozen-large](frozen-large/) 与 [final-large](final-large/) | 首轮冻结与最终产品分别重建，512 KiB 命令、共享键及闭环尾部 |
| [adopted](adopted/) 与 [final-ci](final-ci/) | b8c1a6ee 的 11 个完整面板、正式 CI 故障注入收据和成功的原生平台作业 |
| [hot-holdout](hot-holdout/) | b8c1a6ee 与相同基线 ELF 的两臂对照，四调用者逐笔 Sync 的 72 个窗口 |

这些目录各自携带 index.json 和 jobs.json。目录索引给出运行提交及每个 ZIP 和成员的 SHA-256；实验构建的产品 SHA 见 ZIP 内身份文件。执行 `python3 research/full-path-after-137/continuation/reduce_final.py research/full-path-after-137/receipts/hosted/adopted` 可再生最终 summary.json。
