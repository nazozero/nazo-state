"""Run the declared hot and idle studies over one already frozen build pair.

The owning builder supplies its serialized command recorder and held lock.
This module never builds, changes product sources, fetches, publishes or retries.
"""

import json
from pathlib import Path
import sys

from lua_retention_gate import idle_aa_decision


def run_studies(*, protocol, manifest, out, work, common, lock_path, lock_fd,
                server_cpus, driver_cpus, run, save, check_binaries, hot_gate):
    studies = {}
    panel_order = []
    for study in ("hot", "idle"):
        spec = protocol[study]
        studies[study] = {"status": "running", "ab_started": False, "panels": []}
        manifest["retention_studies"] = studies
        save()
        for label, aa in (("aa", True), ("ab", False)):
            if not aa:
                if not studies[study]["aa_gate"]["ab_allowed"]:
                    raise ValueError("A/B entered without its own study's A/A permission")
                studies[study]["ab_started"] = True
                save()
            check_binaries()
            name = f"retention-{study}-{label}"
            directory = out / name
            roles = {"parent": manifest["builds"]["parent"],
                "peer": manifest["builds"]["parent" if aa else "candidate"]}
            command = [sys.executable, str(common / "runner_adapter.py"),
                "--runner", str(common / "lua_research.py"),
                "--startup-output", str(out / (name + "-tcp-startup")), "--",
                "--parent-driver", roles["parent"]["executables"]["driver"]["path"],
                "--candidate-driver", roles["peer"]["executables"]["driver"]["path"],
                "--parent-server", roles["parent"]["executables"]["server"]["path"],
                "--candidate-server", roles["peer"]["executables"]["server"]["path"],
                "--parent-identity", str(out / "parent/identity.json"),
                "--candidate-identity", str(out / ("parent" if aa else "candidate") / "identity.json"),
                "--output", str(directory), "--data-root", str(work / "bench-data" / name),
                "--lock", str(lock_path), "--lock-fd", str(lock_fd),
                "--blocks", str(protocol["blocks_per_panel"]), "--paths", ",".join(protocol["paths"]),
                "--modes", "memory", "--catalog-state", "as-is",
                "--server-cpus", server_cpus, "--driver-cpus", driver_cpus,
                "--seed", str(protocol["seed"])]
            if study == "hot":
                command += ["--workloads", ",".join(spec["workloads"]),
                    "--seconds", str(spec["seconds_per_cell"]), "--min-samples", str(spec["min_samples_per_cell"]),
                    "--warmup-samples", str(spec["warmup_samples"])]
            else:
                # The idle driver ignores these common runner timing fields;
                # its declaration contains exactly sixteen calls, no hot loop.
                command += ["--workloads", spec["workload"],
                    "--seconds", "1", "--min-samples", "1", "--warmup-samples", "0"]
            if aa:
                command.append("--aa")
            run(name + "-panel", command, work)
            check_binaries()
            analysis = out / (name + "-analysis")
            analyzer = "lua_research_analyze.py" if study == "hot" else "lua_retention_analyze.py"
            run(name + "-analysis", [sys.executable, str(common / analyzer), str(directory),
                "--output", str(analysis)], work)
            summary = json.loads((analysis / "summary.json").read_text())
            if summary.get("valid") is not True:
                raise ValueError("invalid study evidence after analysis")
            studies[study]["panels"].append(name)
            panel_order.append(name)
            if aa:
                if study == "hot":
                    gate_protocol = {**protocol, **spec}
                    decision = hot_gate(summary, gate_protocol)
                    decision["policy"] = "all ten hot A/A cases and complete evidence must pass before hot A/B; no idle calibration"
                else:
                    decision = idle_aa_decision(summary, protocol)
                studies[study]["aa_gate"] = decision
                save()
                if not decision["ab_allowed"]:
                    studies[study]["status"] = "inconclusive"
                    save()
                    break
            else:
                studies[study]["status"] = "complete"
                save()
        if study == "hot":
            # Keep the inherited report's A/A-to-A/B attribution beside the
            # per-panel reports, without borrowing the idle experiment's gate.
            run("retention-hot-analysis", [sys.executable, str(common / "lua_research_analyze.py"),
                *(str(out / name) for name in studies[study]["panels"]),
                "--output", str(out / "retention-hot-analysis")], work)
    return {"status": "complete" if all(study["status"] == "complete" for study in studies.values()) else "inconclusive",
        "panel_order": panel_order, "studies": studies}
