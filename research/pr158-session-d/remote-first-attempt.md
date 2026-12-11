# 独立远端首轮：实际成功与失败

会话 D，2026-12-11。研究分支 `ea8b4b3697cd6947728a4d9f8a9893204efa7f94`。
运行：[48761968841](https://github.com/nazozero/nazo-state/actions/runs/48761968841)。

## bounded-dump：实际 3/3

Job `149903915344` 成功。原始日志记录 Release 构建18.60秒，以下三项各一次ok，0失败、77项过滤：

- `bounded_dump_bytes_outlive_the_producer_and_bind_each_new_environment`
- `bounded_dump_declines_optional_cost_without_clearing_or_tripping_the_budget`
- `bounded_dump_restores_the_stack_heap_and_root_after_errors_and_host_unwind`

使用原始runtime源码，active features为coroutine/debug，锁文件的registry项是产品锁的精确子集。
这补齐此前workspace CI漏掉的三项测试，不声称完整runtime 80项都执行。

## 四个性能job：检出失败，未进入编译或测量

| 对象 | Job | 已保留 artifact |
| --- | ---: | ---: |
| hooks | 149903916172 | 16510962837 |
| lifecycle | 149903915678 | 16509982994 |
| bootstrap | 149903915967 | 16510517898 |
| selection | 149903915965 | 16510197961 |

四者均在第二个私有clone中的 `parent/checkout` 失败。下载hooks原始artifact确认错误：

```text
fatal: unable to read tree (3207c15d75d926846fde6d3e368d4de81a4dca3d)
```

输入仓库先前的commit验证和candidate diff读取成功；尚不能据此断言Git内部失败机制。
修正改为从该已验证对象数据库创建独立worktree；parent/candidate仍依次使用同一源码绝对路径。
没有更换版本、放宽功能/profile对等检查，也没有测量结果可供筛选或重算。
hooks原始ZIP的SHA256为 `ed86f12f18a1589ba7f99eb7d96f5574c8a874ad94e498a987eb33d266d41c2b`。
四份失败job日志与bounded-dump原始日志均已另存，下一运行具有新的源码及run身份。
