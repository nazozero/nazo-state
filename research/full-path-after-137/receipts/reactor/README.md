# 单核事件循环的完整实验

两组候选共 180 个窗口、728,064 个逐笔回复。进入本目录还原原始数据、源码、SHA-256、匹配构建参数与逐场景结论。

```sh
sha256sum --check PARTS.sha256
cat reactor.part-[0-9][0-9][0-9] > reactor.tar.gz
sha256sum --check ARCHIVE.sha256
tar -xOf reactor.tar.gz README.md
```
