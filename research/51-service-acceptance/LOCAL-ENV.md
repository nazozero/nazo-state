# 本地执行资格

源码获取核对了 22 个相关文件的 Git blob 身份，并与 C 的构建收据比对了全部七个服务构建文件。Rust 1.100.0（0ef1bc386），Cargo 1.100.0（3acc79c0c）。本地未出具最终 ELF 收据或性能样本。

编译窗口内，Linux 6.18.64 共享 guest 允许绑定 vCPU 0–8，/workspace 为 ext4 虚拟块设备 /dev/vdb，还剩约 449 MiB；/tmp 是 tmpfs。观察到 vdb 有 128 个在途 I/O，loadavg 达 27.14/15.34/7.79。从 ext4 启动 cargo -V 用 63.868 s 并发生 722 次 major faults，从 tmpfs 启动相同版本用 0.038 s。并行编译一次收到 SIGKILL，单任务恢复时执行节点失联。节点重新可用后不重复定时。性能验收使用独立 runner 上从固定源重建的 ELF。

本地 cgroup、PSI 与物理核独占不可核验。Netlink socket 诊断返回 EPERM，独立子进程夹具通过 pidfd_getfd 与 SO_MEMINFO 可读取双端分配。正式资源数字来自有完整 wait4、socket、PSS 与 TIME_WAIT 回收记录的远端实测。
