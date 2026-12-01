#!/usr/bin/env python3
"""Recompute the U51 resource trial using verified replies and original wait4 CPU."""
import json
import math
from pathlib import Path
import sys


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def check_resource(path):
    rows = [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
    obs = {r["phase"]: r for r in rows}
    require(len(obs) == len(rows), "duplicate resource phase")

    def data(phase):
        return obs[phase]["data"]

    cfg = data("configuration")
    probes = {p: r["data"] for p, r in obs.items() if "completed" in r["data"]}
    require(len(probes) == 1 + 2 * cfg["cycles"], "missing normal GET cohort")
    for p, d in probes.items():
        require(d["completed"] + d["dropped"] == d["offered"], p + ": lost probe")
        require(d["before_cutoff"] <= d["completed"], p + ": invalid cutoff")
    normal = sum(d["completed"] for d in probes.values())
    big = 0
    for i in range(1, 1 + cfg["cycles"]):
        n = data(f"cycle_{i}_drain")["large_replies_verified"]
        require(n == cfg["readers"] * cfg["requests"], "incomplete large-reply drain")
        big += n
    # Two setup SETs, two one-key DELs, one final EXISTS, one readiness PING.
    require("seed" in obs and "delete" in obs, "missing control completion")
    by_command = {"verified_large_get": big, "completed_normal_get": normal,
                  "seed_del_exists": 5, "startup_ping": 1}
    denom = sum(by_command.values())
    original = data("lifetime_accounting")
    original_matches = (denom == original["all_completed"]
                        and by_command == original["completed_count"])
    if not original_matches:
        require(original["all_completed"] == 1 and
                original["completed_count"] == {"server_state_0a_count": 1},
                "unexpected accounting error")
    usage = {k: data(p) for k, p in [
        ("readers", "readers_lifetime"), ("probe", "probe_lifetime"),
        ("server", "server_lifetime_including_teardown")]}
    require([usage[r]["exit"] for r in ("server", "probe", "readers")] == [-15, 0, 0],
            "unexpected termination")
    cpu_s = {role: v["user_s"] + v["system_s"] for role, v in usage.items()}
    for role, v in cpu_s.items():
        require(math.isclose(v * 1e9 / original["all_completed"],
                             original["cpu_ns_per_completed"][role]),
                role + ": raw CPU and receipt disagree")
    samples = {}
    for name, r in obs.items():
        d = r["data"]
        if "processes" in d:
            samples[name] = {
                "roles": {k: {field: v.get(field) for field in (
                    "rss_KiB", "pss_KiB", "fd_count", "tcp_fd_socket_count",
                    "socket_components_sum", "fd_scan_errors", "sockmem_error", "smaps_error")}
                          for k, v in d["processes"].items()},
                "tcp_port_view": d["tcp_by_service_port"],
            }
    return {
        "original_lifetime_accounting_matches": original_matches,
        "original_denominator": original["all_completed"],
        "verified_commands": by_command, "corrected_denominator": denom,
        "candidate_sha256": cfg["binary_sha256"], "large_payload_B": big * 524288,
        "exit_and_wait4": usage, "cpu_s": cpu_s,
        "cpu_us_per_completed": {k: v * 1e6 / denom for k, v in cpu_s.items()},
        "combined_cpu_us_per_completed": sum(cpu_s.values()) * 1e6 / denom,
        "observer_cpu_s": data("observer_lifetime")["cpu_ns"] / 1e9,
        "wait_after_clients_exit_s": obs["post_close_residual_tcp"]["elapsed_s"]
                                     - obs["closed_clients"]["elapsed_s"],
        "residual": data("post_close_residual_tcp"), "snapshots": samples,
        "probe_cohorts": {k: {field: d[field] for field in (
            "offered", "completed", "before_cutoff", "dropped", "generator_ns",
            "tcp_ns", "e2e_ns", "goodput_by_cutoff_ops_s", "goodput_with_drain_ops_s")}
                          for k, d in probes.items()},
    }


if __name__ == "__main__":
    default = Path(__file__).resolve().parent / "results/host-resource/resource.jsonl"
    source = Path(sys.argv[1]) if len(sys.argv) > 1 else default
    print(json.dumps(check_resource(source), indent=2, ensure_ascii=False))
