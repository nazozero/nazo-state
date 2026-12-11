from pathlib import Path
import subprocess,ast,hashlib,json
r=Path('/workspace/scratch/7762e8fd4970');out=r/'validation/modularity-perf/bundle/tools/research/pr158_session_f_modularity_perf';old=subprocess.check_output(['git','-C',str(r/'perf-f'),'show','7411d47f631994b5248470fb3f216ed2519fe898:tools/research/pr158_session_f/cluster_perf.py']).decode();tree=ast.parse(old)
names=('measure','sampled_nodes','load_histogram','connection_capacity','stop_child','summarize')
functions={name:hashlib.sha256(ast.dump(next(n for n in tree.body if isinstance(n,ast.FunctionDef) and n.name==name),include_attributes=False).encode()).hexdigest() for name in names}
protocol=dict(schema='pr158-f-modularity-protocol-v1',origin_health_harness='7411d47f631994b5248470fb3f216ed2519fe898',origin_measured_run=48771154880,
  base='b266f875110e982443b9a03512973e52739253b2',aa_pairs=6,ab_pairs=6,surfaces=['standalone'],clients=[1,4],workloads=['get','mixed50'],pipeline=16,keys_per_client=64,value_bytes=32,
  milliseconds=1000,max_milliseconds=5000,min_pooled_batches=1000,max_batches=1000000,connection_limit=128,capacity_connections=5,capacity_ping_rounds=2,
  inclusive_bounds={'commands_per_second':[.95,1.05],'cpu_ns_per_command':[.95,1.05],'p99_us':[.85,1.15]},gate_statistic='per-case median paired A2/A1; failure stops before any AB fixture; no retry/trim/drift subtraction',
  expected_cells=96,inherited_function_ast_sha256=functions,scope='Same-source compile-time feature selection only. No performance result is present in this preparation bundle.')
(out/'protocol-origin.json').write_text(json.dumps(protocol,indent=2)+'\n')
workflow=r/'validation/modularity-perf/bundle/.github/workflows/pr158-session-f-modularity-perf.yml'
(out/'workflow-contract.json').write_text(json.dumps(dict(branch='research/pr158-session-f-modularity-perf-20261211',source=protocol['base'],workflow='.github/workflows/pr158-session-f-modularity-perf.yml',workflow_sha256=hashlib.sha256(workflow.read_bytes()).hexdigest(),job='same-source-serial',auth_scope='contents:read',publication='Root review followed by explicit branch push; preparation starts no job'),indent=2)+'\n')
p=out/'modularity_static_checks.py';text=p.read_text();text=text.replace("self.assertEqual(manifest['source'],BASE)","self.assertEqual(manifest['source'],BASE)\n        workflow=HERE/Path(manifest['workflow']).name\n        if not workflow.exists():workflow=HERE.parents[2]/manifest['workflow']\n        self.assertEqual(digest(workflow),manifest['workflow_sha256'])\n        content=workflow.read_text();self.assertIn('branches: [research/pr158-session-f-modularity-perf-20261211]',content)\n        self.assertIn('if: always()',content);self.assertIn('if-no-files-found: error',content)")
p.write_text(text)
