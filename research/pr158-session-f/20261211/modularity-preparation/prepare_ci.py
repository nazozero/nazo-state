from pathlib import Path
import subprocess,ast
r=Path('/workspace/scratch/7762e8fd4970');out=r/'validation/modularity-perf/bundle/tools/research/pr158_session_f_modularity_perf'
s=subprocess.check_output(['git','-C',str(r/'perf-f'),'show','7411d47f631994b5248470fb3f216ed2519fe898:tools/research/pr158_session_f/run_health_ci.py']).decode()
start=s.index('import argparse');end=s.index('\ndef run(args):')
common=s[start:end].replace('import cluster_perf as perf','import modularity_perf as perf').replace('import cluster_perf_receipts as receipts','import modularity_receipts as receipts')
a=common.index('BASE = ');b=common.index('\n\ndef require(',a)
common=common[:a]+'''from modularity_contract import BASE, HELPER_SHA256, CORE, SERVICE
WIRE_PATH = "tools/redis_compat/pr158_performance/driver.rs"
PREFIX = "tools/research/pr158_session_f_modularity_perf"
WORKFLOW = ".github/workflows/pr158-session-f-modularity-perf.yml"
''' +common[b:]
common=common.replace('except ProcessLookupError:\n        return','except ProcessLookupError:\n        pass')
common=common.replace('schema="pr158-session-f-health-ci-v1"','schema="pr158-session-f-modularity-ci-v1"')
common=common.replace('base=BASE, patch_sha256=PATCH_SHA, builder_sha256=BUILDER_SHA, steps=[],','base=BASE, experiment_variable="exact full-default versus only replication/cluster/sentinel disabled at identical source", steps=[],')
common=common.replace('New O3/off/debug0/global-CGU128 full-service ELFs for a paired native Memory TCP experiment only; inherited health oracle results do not claim correctness tests of these new ELF bytes.','New same-source O3/off/debug0/global-CGU128 production ELFs, full/reduced capability selections. Standalone native Memory only; not a source-change study and not default-feature nonregression against old 256/3207. JSON/Lua/Search compositions with A require separate validation.')
common=common.replace('builder_clock_note="The unmodified B builder calls its --actual-time field clock_tool_observation. This CI wrapper passes a value explicitly prefixed \'ci-runner UTC\'; it is runner time, never a clock-tool claim."','builder_clock_note="This dedicated builder records CI-runner UTC explicitly; never a clock-tool claim."')
(out/'modularity_ci.py').write_text('''#!/usr/bin/env python3
"""Prepare/build/measure fixed b266 full versus reduced capabilities serially in CI.
Importing this file performs no build or workload. Root reviews and publishes
this bundle separately; merely preparing it does not start a workflow.
"""\n'''+common)
# Include contract in source-drift binding while preserving original wire source as h.paths[-1].
p=out/'modularity_perf.py';t=p.read_text();t=t.replace('compat / "wire.py", compat / "topology.py",','Path(__file__).with_name("modularity_contract.py").resolve(),\n             compat / "wire.py", compat / "topology.py",');p.write_text(t)
