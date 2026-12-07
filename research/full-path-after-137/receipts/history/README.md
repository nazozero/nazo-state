# 历史逐窗原表

在空目录中还原原始 CSV。每个压缩成员均可独立校验，按序串联后字节流包含原始 BOM 和换行。

```sh
gzip -dc "$src"/paired-[1-3].gz > paired-rounds.csv
gzip -dc "$src"/rounds-full.csv.gz > rounds-full.csv
sha256sum -c "$src"/ORIGINAL.sha256
python3 "$repo"/research/full-path-after-137/historical.py paired-rounds.csv summary.csv
```

paired-rounds.csv 包含两台主机 4,480 个配对。rounds-full.csv 是另外两台主机的独立窗口。原始身份核查在上一级 historical-lineage.tar.gz，配对原表的全部可算指标在 historical-paired.csv.gz。
