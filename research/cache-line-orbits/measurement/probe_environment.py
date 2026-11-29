#!/usr/bin/env python3
"""Read-only hardware visibility probe; no performance claims from CPUID labels.

Usage: python3 measurement/probe_environment.py > results/environment.json
The small C helper uses CPUID and perf_event_open only for diagnostics. The Rust
data-structure prototype itself remains safe Rust.
"""
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile

C_SOURCE = r'''
#define _GNU_SOURCE
#include <cpuid.h>
#include <errno.h>
#include <linux/perf_event.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

int main(void) {
    unsigned a,b,c,d;
    unsigned maximum = __get_cpuid_max(0, 0);
    printf("{\"maximum_basic_leaf\":%u,\"caches\":[", maximum);
    int first=1;
    if (maximum >= 4) for (unsigned sub=0; sub<32; ++sub) {
        __cpuid_count(4, sub, a,b,c,d);
        unsigned type = a & 31;
        if (!type) break;
        unsigned long long size = (unsigned long long)((b & 4095)+1)
            * (((b >> 12)&1023)+1) * (((b>>22)&1023)+1)
            * ((unsigned long long)c+1);
        printf("%s{\"leaf\":4,\"subleaf\":%u,\"type\":%u,\"level\":%u,"
               "\"line_bytes\":%u,\"partition_count\":%u,\"ways\":%u,"
               "\"sets\":%llu,\"bytes\":%llu,\"logical_sharers_label\":%u}",
               first?"":",", sub,type,(a>>5)&7,(b&4095)+1,
               ((b>>12)&1023)+1,((b>>22)&1023)+1,(unsigned long long)c+1,
               size,((a>>14)&4095)+1);
        first=0;
    }
    printf("],\"pmu_open_probes\":[");
    unsigned long long configs[]={PERF_COUNT_HW_CPU_CYCLES,
       PERF_COUNT_HW_INSTRUCTIONS,PERF_COUNT_HW_CACHE_MISSES,
       PERF_COUNT_HW_BRANCH_MISSES};
    const char *names[]={"cycles","instructions","cache_misses","branch_misses"};
    for (unsigned i=0;i<4;++i) {
        struct perf_event_attr attr;
        memset(&attr,0,sizeof(attr));
        attr.type=PERF_TYPE_HARDWARE; attr.size=sizeof(attr);
        attr.config=configs[i]; attr.disabled=1;
        attr.exclude_kernel=1; attr.exclude_hv=1;
        errno=0;
        int fd=(int)syscall(__NR_perf_event_open,&attr,0,-1,-1,0);
        int error=errno;
        printf("%s{\"event\":\"%s\",\"available\":%s,\"errno\":%d,\"error\":\"%s\"}",
          i?",":"",names[i],fd>=0?"true":"false",fd>=0?0:error,fd>=0?"":strerror(error));
        if(fd>=0) close(fd);
    }
    printf("]}\n");
    return 0;
}
'''


def read(path):
    try:
        return Path(path).read_text().strip()
    except OSError as exc:
        return {"unavailable": str(exc)}


def command(args):
    result = subprocess.run(args, text=True, capture_output=True, check=False)
    return {"args": args, "returncode": result.returncode,
            "stdout": result.stdout.strip(), "stderr": result.stderr.strip()}


def main():
    cpuinfo = read("/proc/cpuinfo")
    first_cpu = cpuinfo.split("\n\n")[0] if isinstance(cpuinfo, str) else cpuinfo
    affinity = sorted(os.sched_getaffinity(0))
    affinity_test = {"before": affinity}
    try:
        os.sched_setaffinity(0, {affinity[0]})
        affinity_test["pinned"] = sorted(os.sched_getaffinity(0))
        affinity_test["success"] = affinity_test["pinned"] == [affinity[0]]
    except OSError as exc:
        affinity_test["error"] = str(exc)
    finally:
        os.sched_setaffinity(0, set(affinity))
    with tempfile.TemporaryDirectory(prefix="nazo-hardware-probe-") as temporary:
        source = Path(temporary) / "probe.c"
        binary = Path(temporary) / "probe"
        source.write_text(C_SOURCE)
        compile_result = command(["cc", "-O2", str(source), "-o", str(binary)])
        if compile_result["returncode"] == 0:
            probe = command([str(binary)])
            hardware = json.loads(probe["stdout"]) if probe["returncode"] == 0 else probe
        else:
            hardware = compile_result
    rustc = command(["/home/agent/.cargo/bin/rustc", "+1.100.0", "-Vv"])
    output = {
        "schema": 1,
        "probe_source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "platform": platform.platform(),
        "cpuinfo_first_processor": first_cpu,
        "meminfo": read("/proc/meminfo"),
        "affinity": affinity_test,
        "sysfs_cache_visible": Path("/sys/devices/system/cpu/cpu0/cache").exists(),
        "cgroup_cpu_max": read("/sys/fs/cgroup/cpu.max"),
        "cgroup_memory_max": read("/sys/fs/cgroup/memory.max"),
        "perf_event_paranoid": read("/proc/sys/kernel/perf_event_paranoid"),
        "hardware": hardware,
        "rustc": rustc,
        "limits": [
            "CPUID and /proc expose virtualized labels; they do not prove cache exclusivity or effective cache allocation.",
            "Affinity pins this guest process to a guest CPU; it does not reserve an isolated physical core.",
            "A failed PMU open means no hardware counters can be claimed from this probe.",
            "Timing results in this environment are exploratory and require independent bare-metal reproduction."
        ]
    }
    print(json.dumps(output, indent=2))


if __name__ == "__main__":
    main()
