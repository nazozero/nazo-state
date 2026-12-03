# 单实例 String/TTL 双向迁移

本工具把一个已停写的单实例迁到新的空目录，重开并核对每个字节和期限，最后才把业务可写入口切到新一代目录。回迁执行同一条命令，读取当前在用的一代。生产基线为 `1be418ac11b1df90e8291968b74f0a56ea16e70f`。本目录是库的外部消费者。工程候选的资格见[验收记录](evidence/RESULTS.md)。

| 端点 | 当前接纳的实例合同 |
|---|---|
| Redis 8.12.0 / Valkey 9.2.1 | 官方独立单实例、DB 0、二进制 String、永久或绝对毫秒期限。工具托管服务使用私有 Unix socket、AOF always。保留 AOF 本机同步与 Nazo 确认合同的区别 |
| Nazo Write | 冻结版字节服务。逐笔 OS 写后发布；迁入完成及业务会话交接必须成功取得显式屏障。两次交接间的普通成功回复不保证掉电零损失 |
| Nazo Sync | 原有同步后发布合同。以公开 DurableStore 导入，重开时校验逻辑状态。两个 Nazo 模式都需要本机持久目录 |
| Kevy Embedded 7.0.0 | 官方宿主内单分片 Memory 永久字节状态，clean handoff 使用官方快照；会话中的普通写没有强持久 ACK。Rust 宿主通过本工具的 `kevy_session` 运行。有限 TTL、其他类型、通用未接管的共享 Store 或任意来源的快照拒绝 |

每次跨引擎迁移必须有一端是 Nazo。参考上限为 32 个权威域键、128 B 键、4 KiB 值以及 64 KiB 活键值总和。空键的十六进制是空字符串；空值和缺失分别核对。迁移保留源绝对期限，传输中到期的键可以消失。工具使用可信同机 UTC；时钟回拨、跨主机时钟不确定、在线双写、无人监管的写者和多租户远程服务均不在合同内。

## 安装

Linux x86_64、Rust 1.100.0、Python 3.13、redis-py 6.4.0；本地文件系统须支持 flock、文件及目录 fsync、同目录原子 rename。安装在独占用户、私有目录。构建外部 helper 使用自己的锁，不修改生产依赖。以下从仓库根目录运行：

```sh
tool=$PWD/tools/string-migrate
export CARGO_TARGET_DIR=$PWD/target
cargo +1.100.0 build --locked --release -p nazo-state-server
cargo +1.100.0 build --locked --release --manifest-path "$tool/Cargo.toml" --bin nazo-migrate-native
python3.13 -m venv /tmp/nz-migrate-venv
. /tmp/nz-migrate-venv/bin/activate
python -m pip install --only-binary=:all: --require-hashes -r "$tool/requirements.lock"
export PATH="$CARGO_TARGET_DIR/release:$PATH"
```

PATH 还须有对应固定版本的官方 `redis-server` 或 `valkey-server`。默认识别 24001 冻结服务 ELF；自行从固定源码重建时，从受信构建收据取其 SHA-256 并设置 `NAZO_SERVICE_SHA256`。配置值属于部署信任根。不要从待鉴定的未知二进制自行生成并信任它。完整重建、取官方执行文件和测试见[复现脚本](tests/replay.sh)。

## 准备合同并接管源端

先复制 [contract.example.json](contract.example.json)。填入业务实际使用的**命令及选项**、客户端合同、源和目标 ACK、当前代际，以及业务可创建的完整键域。键按十六进制编码，大小写重复也拒绝。工具将在线/离线实际观察到的源状态与键域核对；无法从数据内容推断客户以后会执行哪些命令。默认事务 pipeline、MULTI/EXEC/WATCH、未知命令或选项均须在迁移前挡住。不得将其改写为非事务 pipeline。

有两种受支持的源端入口：

1. **已经纳入同一部署写者控制的业务。** 用 `init ROOT PROFILE` 建立新的私有工作区，再通过 `session ROOT EXPECTED_GENERATION -- BUSINESS ...` 启动真实业务。业务可以连续运行；迁移需等业务主动停止、排空且正常退出。该入口接管的是从该工作区实际运行出来的状态。它不接受任意旧目录、旧快照或“我已停写”标志。Kevy 宿主用 [kevy_session](src/lib.rs) 包住一个业务生命周期，收到只借用的字节操作句柄，返回后保存官方快照并交回所有权。[可运行 Rust 示例](examples/kevy_business.rs)
2. **已有数据的 Redis/Valkey 官方容器。** 用 `take-docker ROOT PROFILE CONTAINER CONTRACT`。**此命令会在预检通过后有意停止源容器。** 只接纳已经隔离应用、使用固定镜像、`--network none --rm`、禁止重启、单人管理 Docker daemon、独占命名本地卷挂载于 /data 的源端。固定命令参数为 `--appendonly yes --appendfsync always --databases 1`；可使用官方服务二进制作 entrypoint。实际版本与镜像、进程、其他挂载/命名空间使用者、客户端排空、配置、角色、模块和集群状态都会检查。默认 Redis 镜像入口可能装载额外模块，出现这种情况会拒绝。只认可内建组件与 String 数据；不能为取得资格而在原生产库擅自卸载模块。迁移前用只读脚本原子取得受限逻辑状态；该入口额外拒绝超出 Lua 可精确表示的绝对毫秒、超过 64 MiB 或 256 个卷条目的历史。正常退出且旧容器 ID 已消失后，保留原命名卷，以只读方式复制到新工作区，再与停机前的独立逻辑观测核对。旧卷不自动删除，也不能重新挂载接写。若容器已停止、可自动重启、可能存在其他写者，或无法独占部署控制权，则拒绝。此入口需要受信宿主的 Docker CLI 和 daemon 管理权限；普通业务或日常迁移无需该权限。

典型操作如下。把路径和业务命令换成实际值。以下两个建库入口只选择一个，目标工作区必须不存在。

```sh
python "$tool/migration.py" take-docker /srv/state-cut redis "$SOURCE_CONTAINER" forward.json
# 或者，从一次新的受控部署开始
python "$tool/migration.py" init /srv/state-cut redis
python "$tool/migration.py" session /srv/state-cut g-initial -- ./business
```

## 迁入、接写、重开与回退

```sh
python "$tool/migration.py" status /srv/state-cut
python "$tool/migration.py" move /srv/state-cut forward.json g-nazo
python "$tool/migration.py" session /srv/state-cut g-nazo -- ./business
python "$tool/migration.py" session /srv/state-cut g-nazo -- ./check-business-reads
python "$tool/migration.py" move /srv/state-cut reverse.json g-rollback
python "$tool/migration.py" session /srv/state-cut g-rollback -- ./business
```

反向合同把 source/target、source_ack/required_ack 换成实际方向，并把 generation 设为 `g-nazo`。必须包含目标接写后可能新建的键。成功回迁得到一份新状态，旧 `g-initial` 的内容可能早已过时。记录中的 captured 和 verified 表示捕获及重开时观察到的键数；迁移中自然到期可以导致两者不同。业务以 status 的代际和上线验证为准。

Redis/Valkey 业务进程从 `NAZO_SOCKET` 取得私有 Unix socket。Nazo 字节业务从 `NAZO_PORT` 取得本命名空间的 127.0.0.1 端口；请在专用、只有 loopback 的网络命名空间中同时运行 session 和业务，例如 Docker `--network none`。客户端保持 RESP2、DB 0、无 AUTH、二进制回复；只有业务原本使用非事务流水线时才可声明该命令形状。Kevy 的应用保持宿主内调用，Rust 包的业务集成仅提供 get/set/remove。服务或宿主改动启动方式是显式迁移成本。

## 工具确实验证了什么

- 同一私有工作区的所有业务和迁移共用非阻塞 OS 独占锁。代际必须匹配；锁跨服务和业务子进程继承。开始业务前持久化进行中标志，正常退出、无遗留业务进程组、网络客户端排空且相应屏障或 Kevy 快照成功后才封存。写者存在时 move 直接失败。业务必须等待所有请求结果、不得后台逃逸或绕过受控入口。进程终止本身不能证明客户已经处理了所有未知回复。
- 每个封存代际有完整目录内容摘要；迁移只在副本上重放源。Nazo 在源副本清扫后，用公开 API 按清单取原值和原截止，匹配前后驻留数；新活键遗漏时没有部分导出。Redis/Valkey 在没有写者的实例上 SCAN，消除相同重复，拒绝冲突、非字符串、未知键及超限。Kevy 快照遇有限 TTL 立即拒绝。
- 目标必须是从未存在的目录。全量写入后重新打开，核对字节、期限和全集；目录内容、目录项和新的活动指针依次持久化。只有 active.json 的原子替换可以改变可写代际。迁移和封存会读完整历史、复制目录、重开并占用完整恢复内存；这些成本均需纳入业务停写和容量预算。
- 服务器版本、网络、目录和源端事实可以检查。客户命令清单的完备性、应用层未知提交、可信时钟、备用磁盘空间、未授权同 UID/管理员写者、宿主接入隔离和外部路由必须由部署方按实际证据保证。无法证明其中任一必要条件时不要开始。工具没有客户流量推断或路由控制权。

## 失败及重试

| 现场状态 | 权威与处理 |
|---|---|
| 合同、源端或键域预检拒绝 | 目标未发布。修正有依据的合同或选择适用业务；不得忽略漏键或手动改摘要 |
| 导入中断、校验失败、目标已存在 | 查看 status；原代际仍活动时，保留失败目录供复核，使用全新代名重试。即使部分目标 WAL 可正常重开，也不能接写 |
| 指针替换/目录同步时发生错误或进程消失 | 结果可能不确定。停止路由，重读活动指针，与封存完整性和可恢复备份核对；只开放一个经核对的代际。不要盲目重试非幂等命令 |
| session-in-progress 或残留持锁子进程 | 工作区拒绝迁移。由部署负责人检查进程、结果未知请求、最后确认前缀与备份；停止遗留进程，单独恢复并重新验收。没有跳过脏状态的强制开关 |
| intake-in-progress | 持久记录包含原容器 ID、镜像和命名卷。先确定容器实际状态；如果已经退出，保留卷并按原配置在隔离环境恢复核查。未成功核对的工作区不提供业务入口 |
| 需要清理 | 先归档故障收据，确认目录不是活动代、未被使用且不再作为回退依据。工具不会自动删除源代、失败代或命名卷 |

## 真实业务签收所需输入

业务负责人须提供客户端/库及版本、命令和选项、事务与重试依赖、部署和信任边界、最大键数/键值大小/总量、全部键来源、TTL 时钟及有效期限范围、峰值内存/磁盘和历史长度、停写与路由负责人、处理未知写的办法、所需 RPO 与完整回切 RTO。以实际客户端演练接写、重开、反向迁移并计入整个停写窗口。当前只有参考验收；没有客户签收或生产 SLA。
