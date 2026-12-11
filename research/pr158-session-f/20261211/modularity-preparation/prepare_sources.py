from pathlib import Path
import subprocess,hashlib,json,ast
root=Path('/workspace/scratch/7762e8fd4970');out=root/'validation/modularity-perf/bundle/tools/research/pr158_session_f_modularity_perf';old=root/'perf-f';commit='7411d47f631994b5248470fb3f216ed2519fe898'
def original(name):return subprocess.check_output(['git','-C',str(old),'show',commit+':tools/research/pr158_session_f/'+name]).decode()
text=original('cluster_perf.py');doc_end=text.index('"""',text.index('"""')+3)+3
text='''#!/usr/bin/env python3
"""Session F same-source capability-cost study, standalone TCP only.

The only experiment variable is the exact full-default versus reduced compile-time
feature selection at the same b266 source. This runner cannot start Cluster.
GET/MIX50, C1/C4, P16, 32-byte values, 64 keys/client. AA6 then AB6, balanced
order, original fixed median ratio gates. Measurements/capacity/checks/cleanup
are inherited from the actually run health protocol, with no service execution
at preparation time. Closed-loop pooled batch P99 is not production P99.
"""''' +text[doc_end:]
text=text.replace('cluster_perf_receipts','modularity_receipts').replace('cluster_perf_topology','modularity_topology').replace('cluster_perf_common','modularity_common')
text=text.replace('RANGES = ((0, 5460), (5461, 10922), (10923, 16383))','SURFACES = ("standalone",)')
text=text.replace('itertools.product(("standalone", "cluster"),','itertools.product(SURFACES,')
# Remove all Cluster snapshot/slot parsing helpers and replace fixture with an
# explicit one-node standalone implementation. Core measurement is unmodified.
a=text.index('def parse_slots(');b=text.index('def connection_capacity(',a);text=text[:a]+text[b:]
a=text.index('@contextmanager\ndef fixture(');b=text.index('\ndef sampled_nodes(',a)
text=text[:a]+'''@contextmanager
def fixture(args, h, binary, surface, masks, directory, used_ports):
    require(surface == "standalone" and args.surfaces == "standalone",
            "modularity experiment permits standalone only; Cluster cannot start")
    import binascii
    slot = binascii.crc_hqx(b"f-bench", 0) & 16383
    with ExitStack() as stack:
        reservations = Reservations(1, used_ports)
        stack.callback(reservations.close)
        port = reservations.ports[0]
        node_dir = directory / "node-0"
        node_dir.mkdir()
        pins = masks["owner"]
        command = [str(binary), f"127.0.0.1:{port}", str(CONNECTION_LIMIT)]
        log_path = node_dir / "server.log"
        log = stack.enter_context(log_path.open("wb"))
        reservations.release(0)
        child = subprocess.Popen(command, cwd=node_dir, stdout=log, stderr=log,
                                 preexec_fn=lambda pins=pins: os.sched_setaffinity(0, pins))
        stack.callback(stop_child, child)
        node = dict(name="node-0", child=child, pid=child.pid, port=port, bus=None,
                    cpus=pins, connection_limit=CONNECTION_LIMIT, owner=True,
                    command=command, log=str(log_path))
        nodes = [node]
        save_json(directory / "processes.json", [{k: v for k, v in node.items() if k != "child"}])
        def ready():
            check_alive(nodes)
            return h.topology.request(port, "PING") == ["+", "PONG"]
        h.topology.wait_for(ready, args.startup_timeout)
        connection_capacity(args, h, nodes, directory)
        probe = TAG + ":topology-probe"
        require(h.topology.request(port, "SET", probe, "value") == ["+", "OK"], "standalone SET probe failed")
        require(h.topology.bulk(h.topology.request(port, "GET", probe)) == "value", "standalone GET probe failed")
        require(h.topology.request(port, "DEL", probe) == [":", "1"], "standalone probe cleanup failed")
        save_json(directory / "topology-before.json", dict(slot=slot, owner="node-0", expected=None, snapshot=None))
        yield nodes, node, None, slot

''' +text[b:]
# Eliminate unreachable Cluster calls from run_cell as a second closure boundary.
a=text.index('                if expected is not None:\n',text.index('def run_cell('));b=text.index('                row = measure(',a);text=text[:a]+text[b:]
a=text.index('                if expected is not None:\n',text.index('def run_cell('));b=text.index('                result = dict(',a);text=text[:a]+text[b:]
text=text.replace('topology_verified=expected is not None,','topology_verified=False,')
text=text.replace('default=2)\n    parser.add_argument("--ab-blocks", type=int, default=2)', 'default=6)\n    parser.add_argument("--ab-blocks", type=int, default=6)')
text=text.replace('    parser.add_argument("--owner-cpus")','    parser.add_argument("--surfaces", choices=("standalone",), default="standalone")\n    parser.add_argument("--owner-cpus")')
text=text.replace('    args = parser.parse_args()\n    set_utc_anchor', '    args = parser.parse_args()\n    require(args.clients == [1, 4] and args.aa_blocks == args.ab_blocks == 6, "frozen study requires C1/C4 and AA6/AB6")\n    require(args.keys == 64 and args.value_bytes == 32 and args.ms == 1000 and args.max_ms == 5000 and args.min_pooled_batches == 1000 and args.max_batches == 1000000, "frozen workload/sample budget changed")\n    set_utc_anchor')
text=text.replace('scope="Native Memory throughput. Cluster topology config is persisted normally. No WAL/Sync throughput, crash-durability, or failover-under-load claim.",','scope="Same b266 source: full-default versus only replication/cluster/sentinel disabled, all other local defaults retained. Standalone native Memory only. No old-source/default-feature nonregression, distributed throughput, WAL/Sync or production-P99 claim.",')
(out/'modularity_perf.py').write_text(text)
# Retain already-reviewed clock/profile/wire helpers in the dedicated receipt module.
receipts=original('cluster_perf_receipts.py')
pieces=[]
for name in ['compiler_identity','feature_list','sha256','read_receipt','std_wire_command','identify_wire','retain_receipts']:
 tree=ast.parse(receipts);node=next(n for n in tree.body if isinstance(n,(ast.FunctionDef,ast.ClassDef)) and n.name==name)
 pieces.append('\n'.join(receipts.splitlines()[node.lineno-1:node.end_lineno]))
(out/'wire_receipt_helpers.txt').write_text('\n\n'.join(pieces)+'\n')
origins={name:{'git':commit,'path':'tools/research/pr158_session_f/'+name,'sha256':hashlib.sha256(original(name).encode()).hexdigest()} for name in ['cluster_perf.py','cluster_perf_receipts.py','build_full.py','run_health_ci.py','static_checks.py']}
(out/'upstream-origins.json').write_text(json.dumps(origins,indent=2)+'\n')
