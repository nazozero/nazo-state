# TimeSeries c776 / ec86 组合正确性：R6

本交付仅是可审源码，尚未编译或执行。common `c776ac89d4a645539c3fa47358a83733aeb9d73c` / tree `a3f328bb3c94eb1d1337841874361bf4d675f60d`；candidate `ec86cb65ba8d9733c42106495a9ace0e43ab317e` / tree `d318b840bc25ed1d5470937a35405b0c2b89e083`，直接 parent 为 common。正常 O3 helper 为 `0030ed83d44f147963fa3fa2c663ad7f94fbe662`，与本套 O0 semantic gates 分开；不把已执行 f1/9c1 或 bbf/7f 结果称为此组合已过。

## 不变的 57 / 3 / 204 合同

实际读取已发布 R2 helper `0f06065e214ec2782edc70006f32587d09f19ccf` / tree `34a93c8a76bb0e5ce7dc93dac6e3117a62397830` 的全部14文件，并对原 source-index、当地冻结正文逐一验证。原五 profile 的 feature args、实际 feature闭包、57个正例、3个预期失败、204个真实 TS peer检查、测试完整名称与执行参数保持不变。timeseries,cluster 无Lua闭包仍包含 replication。原 Cargo fresh=false、Rust1.100/O0/CGU256/debug0/LTOoff、真实rustc命令/ELF全hash、零测试保护、十个oracle字节等同、1299B仅生产fence反向负控，以及 flat owned 失败归档合同全部保留。

| Profile | 原正例 | 新诊断正例 | 原负例 | 原TS peer | 新活跃复制wire |
| --- | ---: | ---: | ---: | ---: | ---: |
| full-green | 24 | 2 | 0 | 102 | 28 |
| timeseries-green | 20 | 0 | 0 | 102 | 0 |
| disabled-lua-green | 4 | 0 | 0 | 0 | 0 |
| full-red | 0 | 0 | 3 | 0 | 0 |
| timeseries-cluster-green | 9 | 1 | 0 | 0 | 0 |
| 总计 | 57 | 3 | 3 | 204 | 28 |

libtest正例合计60，原57与新增3项分列；28项是额外真实活跃复制场景断言，不是原204 TS检查，也不是libtest数量。不重跑额外codec，不新增第三次TS peer矩阵。

## H交界为何选择这些门禁

H的公共改变在 wire `Connection::step_with_session` 和 nested `engine::execute_with_reply` 分别查询 replication_active 后选择 capture；两个边界不能合并。原 effects_tests 直接 begin_enabled 验证收集器，不能直接证明 capture包装的新边界，本套未为凑数追加那些未变内部测试。

`h-active-wire.py` 调用产品树原样 `replication_offsets.exercise`，取 H `051922f5d994f4504bd4372a44eea2bdddd097f6` 的 `effect_wire.py` 既有 Memory 子合同；原1121B H驱动以historical保留。一个fresh服务、RESP2然后RESP3，每协议14个原结果判断全部照搬。真实PSYNC/FULLRESYNC握手启用Primary，随后实际wire/engine路径执行SET、PING/GET、NX失败/INCR错误、连接独立WAIT、PAUSE WRITE/UNPAUSE下GETACK、PUBLISH/SPUBLISH、Lua内PUBLISH及后台expiry传播。受控replica socket保留全部收到的命令帧hex；普通request保留类型化原回复与参数hex。RDB握手由原类断言验证，不冒称新增完整快照raw录制。

仅计入原Memory选择，未执行完整H的Memory/Write-group/Sync-group共84断言矩阵。此门禁不能独自证明活跃复制与TS._LOCAL的所有组合、任意并发activation或两个边界间切换。原TS57及204负责native路径、ACL/DB/deadline/fence、TCP/embedded、Memory/Write/Sync重开；两组覆盖边界分别陈述，不相互冒名。

diagnostics增加现有TCP两项：slowlog动态阈值/零容量，以及Lua错误和EXEC后统计/MONITOR恢复。无Lua timeseries,cluster profile仅再选不依赖Lua的slowlog项。三个选择的Rust正文未改，反映本组合继承H诊断分支后的公共行为。

## 执行、失败与进程回收

现有run.py只增加H stage与计数字段；原stage、compile、ELF、libtest、peer、负控和archive逻辑未改。H的所有子进程继承此stage的原flat owned group，没有setsid。仍用产品树streams.server/matrix.running的原命令、readiness、SIGTERM/4秒fallback/wait流程；观察器只包装原Popen/wait/stdout-close，在实际wait后读取并保存stdout到EOF。若发生SIGKILL fallback、异常退出、未EOF或任一socket/reader未关闭，该新stage失败而不改成成功。

原exercise的ExitStack关闭每协议5个连接，包括1个受控Replica；需实际记录共10个关闭socket与reader、2个Replica关闭、1个服务wait和stdout EOF。最终全组quiescence由未改owned.py确认，只有quiescent输出才可归档；超时、信号、缺ELF、少测试、编译失败、原oracle失败全部保留。Python禁止生成产品树pycache，源码/产品tree前后保持严格身份。

Root负责发布/运行。源准备不执行下面入口：

```sh
python3 harness/tools/research/pr158_timeseries_native_r6_correctness_r1/run.py --repo source --harness harness --target build-target --output evidence-full-green --profile full-green
```

完整plan内各项仍pending。这里没有性能结论、PR采用、更新PR ref或合并动作。
