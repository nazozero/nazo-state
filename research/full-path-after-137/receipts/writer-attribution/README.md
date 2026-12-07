# 同键写者尾部归因

F/FF 为同一候选，X 只撤销短写预留。两个受控连接布局共 36 个无插桩窗口；另有 8 个独立资源诊断窗口。完整归档含源码、分片成员核验、每请求时间戳、匹配结果及反例。以下命令在本目录执行。

```bash
sha256sum -c PARTS.sha256
LC_ALL=C cat writer.part-[0-9][0-9][0-9] > writer-attribution.tar.gz
sha256sum -c ARCHIVE.sha256
tar -xOf writer-attribution.tar.gz ./README.md
```
