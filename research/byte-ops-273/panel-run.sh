set -eu
id=$1
python3 panel.py "$id" tcp
python3 hot268.py "$id"
python3 offer268.py "$id"
mv offered.jsonl "$id-offer.jsonl"
python3 panel.py "$id" embedded
python3 boundary.py "$id"
python3 panel_confirm.py "$id" tcp
python3 panel_confirm.py "$id" embedded
python3 footprint.py "$id"
sha256sum base-server new-server abi meter hot paced > "$id-elf.sha"
{ uname -a; taskset -pc $$; cat /sys/fs/cgroup/cpu/cpu.cfs_quota_us /sys/fs/cgroup/cpu/cpu.cfs_period_us; ldd --version | head -1; } >"$id-env.txt"
tar czf evidence.tgz "$id"-*.jsonl "$id-elf.sha" "$id-env.txt"
touch done
