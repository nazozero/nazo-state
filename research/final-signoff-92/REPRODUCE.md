# 最小复核命令

本分支从fe836dc1创建，生产对象仍为3c439011，所有既有作者/U/S/C证据保持原身份。无需重跑220/18性能、19故障、5RESP或五项交错。

```sh
python3 research/final-signoff-92/audit.py --output /tmp/final92-audit.json
```

可选检查原归档（本轮已经实际执行；CI默认只做不需外部资产的离线检查）：

```sh
gh release download c-write-contract-ce422b4 --repo nazozero/nazo-state \
  --pattern accept92-controls-evidence.tar.gz --pattern accept92-ci-46860268837.zip --dir /tmp/final92-assets
python3 research/final-signoff-92/audit.py \
  --controls /tmp/final92-assets/accept92-controls-evidence.tar.gz \
  --ci /tmp/final92-assets/accept92-ci-46860268837.zip \
  --output /tmp/final92-full-audit.json
```

Draft release需要有仓库读取权限。所有资产先校验固定SHA-256，直接读取归档，不解包二进制、不执行归档里的程序。WAL解码器仅覆盖原控制夹具u64/Vec<u8>无TTL的确切表示，不伪称通用Postcard恢复器。

`evidence/offline-audit.json`是本轮带原件参数的实际结果。CI输出独立artifact，明确标记未传可选资产；不冒充又验证了那些资产。CI仅在本审计分支替换工作流，不影响Draft #92的冻结工作流或既有CI。

对外引用REPORT中的十三项结论及署名拒签界限；不要把新的Git分支或核验进程当成新的独立研究员。完整数据/命令仍引用原不可变提交，避免复制大量原始日志。

