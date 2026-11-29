#!/usr/bin/env bash
# Post-benchmark CI diagnostic of a frozen ELF; no builds, installs or policy changes.
# Existing perf only. Optional sudo: PROFILE_ALLOW_SUDO=1 on GitHub Actions only.
# User on-CPU samples include setup/recovery; they cannot attribute fsync waiting.
set -euo pipefail
[[ $# == 3 ]] || { echo "usage: $0 BENCHMARK_BINARY DATA_DIRECTORY OUTPUT_DIRECTORY" >&2; exit 2; }
binary=$(realpath -- "$1"); mkdir -p -- "$2" "$3"
data=$(cd -- "$2" && pwd); output=$(cd -- "$3" && pwd)
elf_hash=$(sha256sum -- "$binary" | awk '{print $1}')
temporary=$(mktemp -d); case_data=""
trap '[[ -z "$case_data" ]] || rm -rf -- "$case_data"; rm -rf -- "$temporary"' EXIT
perf_bin=""; reason=""; system_perf=$(command -v perf || true)
for candidate in "$system_perf" "/usr/lib/linux-tools/$(uname -r)/perf" /usr/lib/linux-tools/*/perf; do
    if [[ -n "$candidate" && -x "$candidate" ]] && "$candidate" version >/dev/null 2>&1; then
        perf_bin=$candidate; break
    fi
done
summary() {
    python3 - "$output" "$elf_hash" "$perf_bin" "$reason" <<'PY'
import json, pathlib, sys
p = pathlib.Path(sys.argv[1]); cases = [json.loads(x.read_text()) for x in sorted(p.glob("*-4096.json"))]
status = "unsupported" if not sys.argv[3] or (cases and all(c["status"] == "unsupported" for c in cases)) else "sampled" if len(cases) == 3 and all(c["status"] == "sampled" for c in cases) else "incomplete"
r = dict(status=status, reason=sys.argv[4], elf_sha256=sys.argv[2], perf=sys.argv[3], cases=cases,
    scope="Independent post-timing CI diagnostic; user on-CPU only, including setup/warmup/recovery. Cannot attribute synchronization/off-CPU waiting. Do not merge profiled timings into benchmark results.",
    retention="Only bounded text reports and JSON; temporary perf.data and sample streams deleted.")
(p / "status.json").write_text(json.dumps(r, indent=2)+"\n"); print(json.dumps(r))
PY
}
if [[ -z "$perf_bin" ]]; then reason="No executable perf in existing runner packages."; summary; exit 0; fi
printf '%s\n' "$(uname -a)" "$("$perf_bin" version)" > "$output/environment.txt"
sha256sum -- "$binary" "$perf_bin" >> "$output/environment.txt"
for engine in baseline candidate kevy; do
    name="$engine-4096"; case_tmp="$temporary/$name"; mkdir -p -- "$case_tmp"
    case_data=$(mktemp -d "$data/profile-$name.XXXXXX")
    record_exit=0; decode_exit=0; report_exit=0; privilege=user
    prefix=(env PERF_CONFIG=/dev/null)
    args=(record --event cpu-clock:u --freq 999 --no-buildid-cache --output "$case_tmp/perf.data" --
        "$binary" --engine "$engine" --workload write --workers 4 --keys 256 --payload 4096
        --ops 20000 --warmup-ops 256 --shards 256 --directory "$case_data")
    printf '%q ' "${prefix[@]}" "$perf_bin" "${args[@]}" > "$output/$name.command.txt"
    printf '\n' >> "$output/$name.command.txt"
    "${prefix[@]}" "$perf_bin" "${args[@]}" > "$case_tmp/benchmark.json" 2> "$case_tmp/record.stderr" || record_exit=$?
    if [[ $record_exit != 0 && ${PROFILE_ALLOW_SUDO:-0} == 1 && ${GITHUB_ACTIONS:-false} == true ]] \
        && grep -Eqi 'permission|operation not permitted|Access to performance monitoring and observability operations is limited' "$case_tmp/record.stderr" \
        && command -v sudo >/dev/null 2>&1 && sudo -n true 2>/dev/null; then
        head -c 8192 "$case_tmp/record.stderr" > "$output/$name.user-rejection.txt"
        prefix=(sudo -n env PERF_CONFIG=/dev/null); privilege=sudo; record_exit=0
        printf '%q ' "${prefix[@]}" "$perf_bin" "${args[@]}" >> "$output/$name.command.txt"
        printf '\n' >> "$output/$name.command.txt"
        "${prefix[@]}" "$perf_bin" "${args[@]}" > "$case_tmp/benchmark.json" 2> "$case_tmp/record.stderr" || record_exit=$?
        sudo -n chown -R -- "$(id -u):$(id -g)" "$case_tmp" "$case_data" || true
    fi
    env PERF_CONFIG=/dev/null "$perf_bin" script --input "$case_tmp/perf.data" --fields event --no-inline \
        > "$case_tmp/samples.txt" 2> "$case_tmp/decode.stderr" || decode_exit=$?
    env PERF_CONFIG=/dev/null "$perf_bin" report --input "$case_tmp/perf.data" --stdio --header \
        --no-children --show-nr-samples --sort dso,symbol --percent-limit 0.5 \
        > "$case_tmp/report.txt" 2> "$case_tmp/report.stderr" || report_exit=$?
    head -n 100 "$case_tmp/report.txt" > "$output/$name.report.txt"
    for diagnostic in record decode report; do head -c 8192 "$case_tmp/$diagnostic.stderr" > "$output/$name.$diagnostic.stderr"; done
    python3 - "$case_tmp" "$output/$name.json" "$engine" "$elf_hash" "$privilege" "$record_exit" "$decode_exit" "$report_exit" <<'PY'
import json, pathlib, re, sys
p = pathlib.Path(sys.argv[1]); record, decode, report = map(int, sys.argv[6:9])
samples = sum(bool(re.match(r"^\s*cpu-clock(?::u)?:\s*$", s)) for s in (p/"samples.txt").read_text(errors="replace").splitlines())
rejected = bool(re.search(r"permission|operation not permitted|not supported|Access to performance monitoring and observability operations is limited", (p/"record.stderr").read_text(errors="replace"), re.I))
status = "unsupported" if record and rejected else "record_or_workload_failed" if record else "decode_failed" if decode else "report_failed" if report else "no_samples" if not samples else "sampled"
try: benchmark = json.loads((p/"benchmark.json").read_text())
except (ValueError, OSError): benchmark = {}
if status == "sampled" and (benchmark.get("verification", {}).get("keys") != 256 or benchmark.get("recovery", {}).get("verified_keys") != 256): status = "workload_verification_missing"
result = dict(engine=sys.argv[3], elf_sha256=sys.argv[4], privilege=sys.argv[5], status=status,
    event="cpu-clock:u", frequency_hz=999, samples=samples, record_exit=record, decode_exit=decode,
    report_exit=report, workload="write", workers=4, payload_bytes=4096, operations=20000,
    warmup_operations=256, shards=256, verification=benchmark.get("verification"),
    recovered_keys=benchmark.get("recovery", {}).get("verified_keys"),
    percentages="Exclusive user-mode on-CPU sample-period overhead; not wall-time, syscall-wait attribution or throughput. Flat samples only; low counts constrain conclusions.")
pathlib.Path(sys.argv[2]).write_text(json.dumps(result, indent=2)+"\n")
PY
    rm -rf -- "$case_data" "$case_tmp"; case_data=""
done
reason="Completed optional attempts; inspect per-case sample counts and statuses."; summary
