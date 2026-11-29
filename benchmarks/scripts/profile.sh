#!/usr/bin/env bash
# Software CPU profiles of our own spawned benchmark, never system-wide or an
# existing PID. This host is independent of any published local throughput run.
set -euo pipefail

repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
cd -- "$repo_root"
output_root=${1:-"$repo_root/target/profiles"}
mkdir -p -- "$output_root"
output_root=$(cd -- "$output_root" && pwd)
report_root=$(mktemp -d "$output_root/run.XXXXXX")
profile_target_dir="$repo_root/target/profile-build"
profile_binary="$profile_target_dir/release/nazo-state-bench"
perf_bin=""

command_line() {
    local destination=$1
    shift
    printf '%q ' "$@" >> "$destination"
    printf '\n' >> "$destination"
}

find_perf() {
    local candidate system_perf
    system_perf=$(command -v perf || true)
    for candidate in "$system_perf" "/usr/lib/linux-tools/$(uname -r)/perf" /usr/lib/linux-tools/*/perf; do
        if [[ -n "$candidate" && -x "$candidate" ]] && "$candidate" version >/dev/null 2>&1; then
            perf_bin=$candidate
            return 0
        fi
    done
    return 1
}

write_status() {
    python3 - "$report_root/status.json" "$1" "${2:-}" <<'PY'
import json, sys
from pathlib import Path
Path(sys.argv[1]).write_text(json.dumps({
    "status": sys.argv[2], "detail": sys.argv[3],
    "scope": "independent CI CPU profile; do not combine with local TPS tables",
}, indent=2) + "\n")
PY
}

write_status starting
{
    printf 'Scope: independent CI hardware, software sampling only; not a local TPS result.\n'
    date -u '+UTC: %Y-%m-%dT%H:%M:%SZ'
    printf 'Git revision: '
    git rev-parse HEAD
    printf 'Source changes (paths only):\n'
    git status --short
    uname -a
    if command -v lscpu >/dev/null 2>&1; then lscpu; fi
    rustc -Vv
    cargo -V
    if [[ -r /proc/sys/kernel/perf_event_paranoid ]]; then
        printf 'Read-only perf_event_paranoid: '
        cat /proc/sys/kernel/perf_event_paranoid
    fi
    printf 'Cargo lockfiles and profiling script SHA-256:\n'
    sha256sum Cargo.lock benchmarks/Cargo.lock benchmarks/scripts/profile.sh
} > "$report_root/environment.txt" 2>&1

# Install only on the explicitly enabled, disposable GitHub Actions runner.
# No sysctl, capability, security-policy, or global perf setting is modified.
if ! find_perf && [[ ${PROFILE_INSTALL_PERF:-0} == 1 && ${GITHUB_ACTIONS:-false} == true ]]; then
    if command -v sudo >/dev/null 2>&1 && sudo -n true 2>/dev/null; then
        install_log="$report_root/perf-install.txt"
        command_line "$install_log" sudo -n apt-get update
        if sudo -n apt-get update >> "$install_log" 2>&1; then
            command_line "$install_log" sudo -n apt-get install -y linux-tools-common linux-tools-generic
            sudo -n apt-get install -y linux-tools-common linux-tools-generic >> "$install_log" 2>&1 || true
            kernel_package="linux-tools-$(uname -r)"
            if apt-cache show "$kernel_package" >/dev/null 2>&1; then
                command_line "$install_log" sudo -n apt-get install -y "$kernel_package"
                sudo -n apt-get install -y "$kernel_package" >> "$install_log" 2>&1 || true
            fi
        fi
    fi
fi

if ! find_perf; then
    write_status unsupported 'No executable perf from the existing or official runner packages.'
    cat "$report_root/status.json"
    printf 'Reports: %s\n' "$report_root"
    exit 0
fi

{
    printf 'Perf executable: %s\n' "$perf_bin"
    "$perf_bin" version
    sha256sum "$perf_bin"
} >> "$report_root/environment.txt" 2>&1

build=(env "CARGO_TARGET_DIR=$profile_target_dir" "CARGO_PROFILE_RELEASE_DEBUG=2"
    "RUSTFLAGS=-C force-frame-pointers=yes -C debuginfo=2"
    cargo build --release --locked --manifest-path benchmarks/Cargo.toml --bin nazo-state-bench)
command_line "$report_root/commands.txt" "${build[@]}"
if ! "${build[@]}" > "$report_root/build.txt" 2>&1; then
    write_status build_failed 'The instrumented benchmark did not build; see build.txt.'
    tail -n 80 "$report_root/build.txt"
    exit 1
fi
sha256sum "$profile_binary" >> "$report_root/environment.txt"
if command -v readelf >/dev/null 2>&1; then
    readelf -n "$profile_binary" > "$report_root/binary-notes.txt" 2>&1 || true
fi

attempt() {
    local engine=$1 workload=$2 privilege=$3 case_root=$4
    local attempt_root="$case_root/$privilege"
    local record_exit=0 script_exit=0 report_exit=0 annotate_exit=0
    mkdir -p -- "$attempt_root/work"
    local prefix=(env PERF_CONFIG=/dev/null)
    if [[ "$privilege" == sudo ]]; then prefix=(sudo -n env PERF_CONFIG=/dev/null); fi
    local record=("${prefix[@]}" "$perf_bin" record --event cpu-clock:u --freq 99
        --call-graph fp --no-buildid-cache --output "$attempt_root/perf.data" --
        "$profile_binary" --engine "$engine" --workload "$workload" --mode memory
        --threads 2 --shards 256 --keys 65536 --payload 64
        --warmup 1 --seconds 5 --repetitions 1 --sample-every 64
        --ttl-ms 20 --maintenance-ms 100
        --directory "$attempt_root/work")
    command_line "$attempt_root/commands.txt" "${record[@]}"
    "${record[@]}" > "$attempt_root/benchmark.jsonl" 2> "$attempt_root/record.stderr" || record_exit=$?
    # sudo perf may create a root-owned 0600 data file. Adjust only the file this
    # attempt just created, so nonprivileged reporting/artifact upload can read it.
    if [[ "$privilege" == sudo && -f "$attempt_root/perf.data" ]]; then
        sudo -n chown -- "$(id -u):$(id -g)" "$attempt_root/perf.data" >> "$attempt_root/record.stderr" 2>&1 || true
    fi
    local decode=(env PERF_CONFIG=/dev/null "$perf_bin" script --input "$attempt_root/perf.data"
        --fields event,ip,sym,dso --no-inline)
    local report=(env PERF_CONFIG=/dev/null "$perf_bin" report --input "$attempt_root/perf.data"
        --stdio --header --no-children --show-nr-samples --sort dso,symbol
        --percent-limit 0.5 --call-graph graph,0.5,caller)
    local annotate=(env PERF_CONFIG=/dev/null "$perf_bin" annotate --input "$attempt_root/perf.data"
        --stdio --stdio-color never --no-source --percent-type local-period --skip-missing)
    command_line "$attempt_root/commands.txt" "${decode[@]}"
    command_line "$attempt_root/commands.txt" "${report[@]}"
    command_line "$attempt_root/commands.txt" "${annotate[@]}"
    "${decode[@]}" > "$attempt_root/samples.txt" 2> "$attempt_root/script.stderr" || script_exit=$?
    "${report[@]}" > "$attempt_root/report.txt" 2> "$attempt_root/report.stderr" || report_exit=$?
    "${annotate[@]}" > "$attempt_root/annotate.txt" 2> "$attempt_root/annotate.stderr" || annotate_exit=$?
    python3 - "$attempt_root" "$engine" "$workload" "$privilege" "$record_exit" "$script_exit" "$report_exit" "$annotate_exit" <<'PY'
import json, re, sys
from pathlib import Path
path = Path(sys.argv[1])
record_exit, script_exit, report_exit = map(int, sys.argv[5:8])
samples = chains = depth = 0
for line in (path / "samples.txt").read_text(errors="replace").splitlines():
    if re.search(r"\bcpu-clock(?::[A-Za-z]+)?:", line):
        chains += depth >= 2
        samples += 1
        depth = 0
    elif samples and re.match(r"^\s+[0-9a-fA-F]{8,16}\s", line):
        depth += 1
chains += depth >= 2
if record_exit:
    status = "record_or_workload_failed"
elif script_exit:
    status = "decode_failed"
elif not samples:
    status = "no_samples"
elif report_exit:
    status = "report_failed"
elif not chains:
    status = "sampled_without_usable_callchains"
else:
    status = "sampled"
result = {
    "engine": sys.argv[2], "workload": sys.argv[3], "privilege": sys.argv[4],
    "status": status, "event": "cpu-clock:u", "frequency_hz": 99,
    "workers": 2, "measurement_seconds": 5, "warmup_seconds": 1,
    "ttl_ms": 20, "maintenance_ms": 100,
    "scope": "spawned benchmark and its own threads; includes preload/warmup",
    "percentages": "perf exclusive sample-period overhead, not throughput",
    "record_exit": record_exit, "script_exit": script_exit, "report_exit": report_exit,
    "annotate_exit": int(sys.argv[8]),
    "samples": samples, "samples_with_two_or_more_frames": chains,
}
(path / "status.json").write_text(json.dumps(result, indent=2) + "\n")
print(json.dumps(result, sort_keys=True))
PY
}

for engine in nazo kevy; do
    for workload in read write churn txn; do
        case_root="$report_root/$engine-$workload"
        attempt "$engine" "$workload" user "$case_root"
        selected="$case_root/user"
        status=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["status"])' "$selected/status.json")
        # Ordinary permission is attempted first. Elevated recording is restricted
        # to this freshly spawned benchmark; never use -a, --pid, or --uid.
        if [[ "$status" != sampled && ${PROFILE_ALLOW_SUDO:-0} == 1 && ${GITHUB_ACTIONS:-false} == true ]] \
            && command -v sudo >/dev/null 2>&1 && sudo -n true 2>/dev/null; then
            attempt "$engine" "$workload" sudo "$case_root"
            selected="$case_root/sudo"
        fi
        printf '%s\n' "$selected" > "$case_root/selected-attempt.txt"
        printf '\nProfile result: %s %s\n' "$engine" "$workload"
        cat "$selected/status.json"
        head -n 80 "$selected/report.txt"
        # Preserve the concrete kernel/tool rejection in the job log as well as
        # the artifact. These are profiler diagnostics, never an environment dump.
        if [[ $(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["status"])' "$selected/status.json") != sampled ]]; then
            for diagnostic in record.stderr script.stderr report.stderr; do
                printf '\n%s\n' "$diagnostic"
                head -n 30 "$selected/$diagnostic"
            done
        fi
    done
done

python3 - "$report_root" <<'PY'
import json, sys
from pathlib import Path
root = Path(sys.argv[1])
cases = []
for selection in sorted(root.glob("*/selected-attempt.txt")):
    selected = Path(selection.read_text().strip())
    cases.append(json.loads((selected / "status.json").read_text()))
expected = {(engine, workload) for engine in ("nazo", "kevy") for workload in ("read", "write", "churn", "txn")}
observed = {(case["engine"], case["workload"]) for case in cases}
result = {
    "status": "sampled" if len(cases) == len(expected) and observed == expected and all(c["status"] == "sampled" for c in cases) else "incomplete",
    "expected_case_count": len(expected),
    "scope": "independent CI CPU profiles; never merge these timings into local TPS tables",
    "cases": cases,
    "retention": "raw perf.data is an Actions artifact for 14 days; preserve reviewed text reports in git",
}
(root / "status.json").write_text(json.dumps(result, indent=2) + "\n")
print(json.dumps(result, indent=2))
PY
printf '\nReports: %s\n' "$report_root"
