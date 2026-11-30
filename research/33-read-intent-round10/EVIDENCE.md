# 恢复和复算本轮原始证据

192 个固定正式进程全部成功、author 分析完成、独立 `NUMERIC_REVIEW.json` 通过后，已执行 `bundle_evidence.py` 完成无损归档。脚本重新绑定了当前 raw/attempt/compact 的字节与独立审查 inventory，并核对了全部 26 个冻结输入。归档包含 770 个文件，共 3,076,758 字节；SHA-256 为 `8500155809c7bd55375bcb2118bb7e1f9132938bfc826848ab9a262a913cefa3`。

`audit/EVIDENCE_ARCHIVE.json` 记录 `all_members_verified: true` 和 `originals_preserved: true`：全部成员的解压流大小、SHA-256 及成员集合均已核验，归档后还逐一确认原文件字节未变。所有原件仍保留在原目录；归档不重跑任何实验。

归档范围完整包含 `results/raw/`、`results/attempts/`、`results/compact/` 的每个普通文件，以及 `results/controller.log` 和 `results/runner-status.json`。不筛选好坏结果，不改写、不删除原文件。`results/processed/` 保持单独可读；准入、负控、失败日志、源码和审查材料仍在原来的 `audit/` 等路径，未被新的忽略规则隐藏。

本次归档固定在 CPU8，持有已有 `/tmp/nazo-state-round5-timing.lock`（inode 6）；脚本拒绝符号链接、特殊文件、重复成员和路径逃逸。已输出 `results/observations.tar.gz`，随后逐成员解压到读取流核对大小及 SHA-256，验证时未向文件系统解包。归档 SHA 和每个成员的原始/解压 SHA 已写入 `audit/EVIDENCE_ARCHIVE.json`。如果有既存归档、receipt 或失败留下的 `.pending`，脚本拒绝覆盖；先检查原因，不用删除重放来隐藏失败。

## 新 checkout 中恢复

在仓库根目录执行以下命令。只在尚未恢复的 checkout 解包；原工作目录已保留全部证据，无需再次覆盖。

```bash
cd research/33-read-intent-round10
python3 - <<'PY'
import hashlib, json
from pathlib import Path
r = json.loads(Path('audit/EVIDENCE_ARCHIVE.json').read_text())
p = Path(r['archive'])
with p.open('rb') as stream:
    assert hashlib.file_digest(stream, 'sha256').hexdigest() == r['archive_sha256']
assert r['all_members_verified'] is True
print('Archive SHA verified:', p)
PY
tar -xzf results/observations.tar.gz -C .
```

成员名全部以 `results/` 开始，恢复 raw gzip 的原始字节，包含完整精确直方图和所有 stderr。解包不会恢复一个 benchmark 进程，也不会重跑任何已完成的 observation。

## 从原始 bytes 重新分析

通过已连接 GitHub 接口发布时，远端发布 commit 的作者/时间元数据可能不同于本地固定测量 commit。`audit/source/p10-measured-source.bundle` 保留确切的接收基线与被测 source commit 对象；它仅以公共 F8 为前置，不含 F9 未发布研究历史。新 checkout 进行需要 `git show 1b8be0e...` 的独立审核前，在仓库根目录导入：

```bash
git bundle verify research/33-read-intent-round10/audit/source/p10-measured-source.bundle
git fetch research/33-read-intent-round10/audit/source/p10-measured-source.bundle refs/tags/p10-read-intent-measured-source:refs/tags/p10-read-intent-measured-source
```

bundle 大小、SHA 和前置对象见 `audit/source/BUNDLE_RECEIPT.json`。发布 commit 是交付记录，不冒充重新编译或重新测量的来源。

完成恢复后，运行作者分析器即可重新生成独立可读的 `results/processed/summary.json`、`paired.csv` 和 `TABLES.md`：

```bash
flock /tmp/nazo-state-round5-timing.lock taskset -c 8 python3 analyze.py
```

这只复算原始数据，不执行引擎、不选择替代运行。命令中的 CPU8 和共享锁适用于本研究环境；在其他机器上应使用其可用分析 CPU，并与该机器的实验任务协调。完整独立审核脚本还核对冻结源码和 manifest 指定的原 normal ELF 路径；它比纯数据复算需要更多本地环境条件。二进制原件另见 `audit/binaries/`，不可拿重编结果冒充原 ELF。
