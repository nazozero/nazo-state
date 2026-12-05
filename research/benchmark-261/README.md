# 全场景基准阶段记录

实测对象为 [#113 已合并源码](https://github.com/nazozero/nazo-state/commit/ed22e1fdd906ecefa33d75094f1a4e883d265658)。本次提交只归档基准证据。结论及不可比较的场景见 [报告](REPORT.md)，所有汇总格见 [绝对数值表](absolute.csv)。

两份原始容器收据分别包含每轮 JSONL、实际 ELF 哈希、CPU 亲和性、负载驱动及文件校验清单。使用 Python 3 和 tar，在本目录的空副本内执行以下命令即可复算。

```sh
sha256sum -c SHA256SUMS
for host in gb1 bfk; do
    mkdir "$host"
    tar -xzf "$host.tgz" -C "$host"
    (cd "$host" && sha256sum -c data.sha)
done
python3 results.py
```

复算产生 absolute.csv、rounds.csv、paired.csv 和 failed.csv。预期为 3,902 条阶段或轮次、1,458 个汇总格、2,808 条同条件配对。原对象交还没有等价竞品入口。持久化重开控制仅报告对应配置下的观测，不授予设备掉电等价资格。
