# 多键写入的跨连接可见性与过期计数

运行每个引擎的真实 TCP 服务，一个连接循环 MSET 后 DEL，两个独立连接同时执行 MGET。每组包含重复键、缺失键、空键和二进制键。只接受完整的已发布世代或所有键均缺失。还有两个故意分开写或分开删的对照，观察器必须识别部分状态。该探针验证并发一致性，不作性能排名。

另给 16 个不同键通过 SET PXAT 设置同一个绝对毫秒期限，随后在期限前后用单个 DEL 删除全部，附带重复键和缺失键。合法计数为 0 或 16。人工拆开的 DEL 对照能得到 1。

Redis 8.12.0 和 Valkey 9.2.1 原生服务各完成 500 个写删周期，分别观察到 1,939 和 2,009 份合法回复，各自检出两个故意拆开的操作。各自 21 个同期限试验均只返回 0 或 16，两个合法计数都有实测。具体轮次及真实服务 ELF 见本目录的 JSON。

在 #80 客户端环境中执行，使用其固定的 redis-py 6.4.0 与公开的服务器启动器。输出文件要求为新文件。CORE / CLIENT 在被测主机分别为 253 / 254。把下列环境变量替换为 #80 正确性目录、其 Python 依赖目录及本轮脚本目录。

~~~sh
export PYTHONPATH="$clients80/python:$clients80"
for arm in redis valkey; do
  python3 "$fixture/visibility.py" --arm "$arm" --output "race-$arm.json"
  python3 "$fixture/deadlines.py" --arm "$arm" --output "expiry-$arm.json"
done
~~~

待测 Nazo 实现的运行入口为两个脚本的 --arm candidate --binary /path/to/nazo-state-server --mode memory 或 sync。[上游命令、源码与工具身份](https://github.com/nazozero/nazo-state/tree/9725175a4801e068e0dda012d093092887984478/research/multi-kv/clients)

另有 pressure.py 直接验证阻塞连接后的业务后缀。一次输入包含 16 个大 MGET、130 个空 CRLF、MSET、多键 DEL 和最终 MGET。独立连接检查内核发送积压、PING 进展和四键旧态。排空后验证有序答复；提前断开则验证旧态。Memory / Sync 各两格，Sync 加重开。5dbc22cd 作为阴性基线已实测，仅在排空后才能读到其两个未实现错误。[旧版四格](pressure-before.json)

~~~sh
python3 "$fixture/pressure.py" --predecessor --binary "$old_server" --output pressure-before.json
python3 "$fixture/pressure.py" --binary "$candidate" --output pressure-candidate.json
~~~

## 726dd6b3 候选结果

两模式分别完成 500 轮 MSET / 多键 DEL，所有命令回复正确。Memory 两个观察者合计 1,657 份读；Sync 合计 3,634 份读，两个观察者均看到了全部 500 个存活世代。零混合状态。两模式分别 21 轮同期限多键 DEL，9 轮计 16、12 轮计 0；故意拆分对照计 1。慢读四格都实测内核发送积压 1,982,464 B，独立连接仍能 PING；排空后两个命令按序执行，提前断开则两种修改都未进入状态。Sync 重开也符合对应终态。[竞争](new-race-sync.json) · [期限](new-expiry-sync.json) · [背压与断连](new-pressure.json)
