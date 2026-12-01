set -eu
cd /workspace/nazo-stage83-dyn
exec 9>/tmp/nazo-state-round5-timing.lock
flock -x 9
test ! -e dyn83.jsonl
sha256sum -c manifest.sha256 >/dev/null
taskset -pc $$ > affinity.txt
cat /sys/devices/system/cpu/cpu260/topology/thread_siblings_list >> affinity.txt
cat /sys/fs/cgroup/cpu,cpuacct/cpu.cfs_quota_us >> affinity.txt
for rep in 0 1 2 3 4; do
    taskset -c 260 driver/target/release/f82-native-reads "$rep" >> dyn83.jsonl
done
wc -l dyn83.jsonl
