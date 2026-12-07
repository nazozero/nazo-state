# TCP 研究完整收据

共 23 个二进制分片，每片最多 384 KiB。还原后的 gzip 归档为 8,821,961 B，包含各候选补丁、原始实验与反例、两次定速面板的无损时间戳、复现程序、采用结论及独立源码复核。

在本目录运行以下命令逐片校验、按序还原并验证完整归档。

```bash
sha256sum --check PARTS.sha256
LC_ALL=C cat tcp-final.part-[0-9][0-9][0-9] > tcp-final.tar.gz
sha256sum --check ARCHIVE.sha256
tar -xOf tcp-final.tar.gz ./tcp/RESULTS.md
```

在需要展开全部材料时，另建空目录运行 `tar -xzf tcp-final.tar.gz -C 目标目录`，进入该目录后运行 `sha256sum --check SHA256SUMS` 可核对所有内部文件。
