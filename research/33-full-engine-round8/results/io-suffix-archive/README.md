# C1 I/O 续段无损归档

这里保留原固定计划 **165–281** 的 117 个成功进程。它们在较晚的公共锁协议下运行；不能与原 000–163 未协调段合并形成采用统计。**164 已尝试，但原 ENOSPC 使结果不可用，其引擎退出状态仍未知，未重跑。** 原始 manifest/checkpoint/receipt 和每项锁、尝试、结果证据均按原字节保存。

真实原件恢复核验已完成：**706 个文件逐一字节相同**，包括 705 个续段证据文件，以及额外保存的原中断 campaign manifest。每个原 `record.json.gz` 的压缩字节、stdout/stderr、attempt-start/result/lock-release JSON 全部核验；没有只比较反序列化后的对象。原目录未删除或修改。[完整恢复检查](ROUNDTRIP_CHECK.json)

原索引文件共 **127,447,149 字节**。压缩 payload 与索引共 **5,953,935 字节**；这项打包时计数不含随后写入的 870 字节恢复证明和本说明。

| 文件 | 字节 | SHA-256 |
|---|---:|---|
| records.hist.jsonl.xz | 5,777,516 | `5e3692efaa1db75df2fdfafe0739ea31cbe387ce87da0f3a855e2a29ccc3c271` |
| metadata.json.xz | 52,816 | `229a348dd63b689ec1f498038e68da662fa5ad27e0018db941bfecd59a96610c` |
| canonical-stream-receipt.json | 1,680 | `42d529b93d8fa5498150bac30341c9852ed7323a77988c69d3f15901a220e574` |
| archive-receipt.json | 121,923 | `cbe0e326794a19646b9d80d611ce9ee598e2915dbf9e17954d52e582bd7f4c00` |
| ROUNDTRIP_CHECK.json | 870 | `1045e17f84c30bc313167355bb0ee697c1889667afebe88e5a9045ff94f6d10b` |

精确 canonical raw JSONL SHA-256：`e2480f909e9837d88941fe43b33194b2f8219d70649bd04f599913d70fdf2582`。

`records.hist.jsonl.xz` 是既有 `pack_results.py` 的 fragment/histogram-varint 格式，**不是 lzma 解压后即可当原 JSONL 读取的文件**。其他文字、数字拼写及每份 stdout 全部无损；`metadata.json.xz` 保存小文件的原始字节，不改写其历史路径或收据内容。

## 恢复

在项目根目录执行，目标必须是一个不存在的、仓库外的新目录：

```sh
python3 research/33-full-engine-round8/audit/archive_io_suffix.py restore \
  --archive research/33-full-engine-round8/results/io-suffix-archive \
  --out /tmp/nazo-c1-suffix-restored
```

工具在公共 timing lock 内、CPU0 上恢复证据并检查原始全文件 SHA。它不执行 benchmark。原 `record.json.gz` 使用 `gzip.compress(exact_raw_line, compresslevel=1, mtime=0)`；恢复时保留原 10 字节 header，再核对整份压缩文件 SHA。原运行和本次验证环境是 **Python 3.12.14 / zlib 1.3.2**。原始 JSONL/文本字节可移植；逐字节复现 DEFLATE 还需兼容压缩器，不兼容时工具明确失败，不伪称压缩身份相同。现有文件不会被覆盖。

恢复目录包含 `evidence/original-campaign-manifest.json`。要从全部原始记录重跑独立 gap 审计，还需要原 prefix 的无损归档、损坏原 gzip/残片/progress log 的重建证据，以及身份匹配的固定 normal ELF；这些属于另外的前缀/构建证据包。`audit_io_recovery.py` 的 `--suffix`、`--prefix`、`--interrupted-archive`、`--partial-record`、`--progress-log`、`--original-manifest` 与 `--binary` 允许显式指定重定位文件，仍逐一验证原 SHA。[完整归档协议](../../audit/IO_SUFFIX_ARCHIVE.md)

已经生成的独立 gap 审计和全部小型表保留于 [processed-c1](../processed-c1/README.md)，不需要展开这个大型原始流才能阅读全部分段观测；它们的生成没有选择性删行、补值或重跑。
