#!/usr/bin/env python3
"""Rebuild pinned standard-library Rust certificates and replay RUP reasons.
Original inputs are read-only; outputs are compact receipts, not duplicated data.
"""
import argparse
import copy
import hashlib
import json
import subprocess
import tarfile
from pathlib import Path


def digest(data): return hashlib.sha256(data).hexdigest()


def verify_rup_reasons(clauses, cut, proof):
    if proof['assumptions'] != [-x for x in cut]: raise ValueError('extra or changed assumptions')
    assigned = {abs(x):x>0 for x in proof['assumptions']}
    def false(x): return abs(x) in assigned and assigned[abs(x)] != (x>0)
    for literal, reason in proof['unit_steps']:
        if abs(literal) in assigned or not 1 <= reason <= len(clauses): raise ValueError('bad reason identity')
        clause = clauses[reason-1]
        if literal not in clause or any(x!=literal and not false(x) for x in clause): raise ValueError('reason not unit')
        assigned[abs(literal)] = literal>0
    reason=proof['conflict_clause']
    if not isinstance(reason,int) or not 1 <= reason <= len(clauses): raise ValueError('bad conflict identity')
    if not all(false(x) for x in clauses[reason-1]): raise ValueError('conflict not falsified')


def rup(root):
    archive=root/'reviews/rank-cuts/preflight-raw.tar.xz'
    with tarfile.open(archive) as tar:
        base=tar.extractfile('validation/base-rank-m4.cnf').read()
        augmented=tar.extractfile('validation/cuts-m4-d1.cnf').read()
        reasons=tar.extractfile('validation/rup-traces.json').read()
        cut_bytes=tar.extractfile('validation/m4-d1-added-clauses.rup').read()
    assert digest(base)=='1755edca6b0c1a484f74c2656c79737be251985ae9188923569eb627b9cd7353'
    assert digest(augmented)=='569f3586bb9d06a57863c3b9aba9e6e058f3419dd0206be9bd19c073357eee68'
    clauses=[list(map(int,line.split()))[:-1] for line in base.decode().splitlines()[1:]]
    cuts=[list(map(int,line.split()))[:-1] for line in cut_bytes.decode().splitlines()]
    all_clauses=[list(map(int,line.split()))[:-1] for line in augmented.decode().splitlines()[1:]]
    assert len(clauses)==31579 and len(cuts)==145 and all_clauses==clauses+cuts
    traces=json.loads(reasons)
    assert len(traces)==len(cuts)
    units=0
    for i,(cut,trace) in enumerate(zip(cuts,traces),1):
        assert trace['cut_index']==i and trace['cut']==cut
        verify_rup_reasons(clauses,cut,trace['proof'])
        units+=len(trace['proof']['unit_steps'])
    chosen=max(traces,key=lambda x:len(x['proof']['unit_steps']))
    rejected=[]
    for kind in ['assumption','unit','conflict']:
        bad=copy.deepcopy(chosen['proof'])
        if kind=='assumption': bad['assumptions'].append(1054)
        if kind=='unit': bad['unit_steps'][0][0]*=-1
        if kind=='conflict': bad['conflict_clause']=31580
        try: verify_rup_reasons(clauses,chosen['cut'],bad)
        except ValueError: rejected.append(kind)
        else: raise AssertionError('corrupted certificate accepted')
    return {'cuts':len(cuts),'unit_reasons_replayed':units,'base_sha256':digest(base),
            'trace_sha256':digest(reasons),'archive_sha256':digest(archive.read_bytes()),
            'negative_controls_rejected':rejected,'prior_cuts_as_assumptions':False,
            'meaning':'redundant clauses only; not a full-model UNSAT proof'}


if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('frozen',type=Path);parser.add_argument('rustc',type=Path)
    args=parser.parse_args();here=Path(__file__).resolve().parent
    r16=args.frozen/'16/research/round2-math-foundations';r18=args.frozen/'18/research/number-theory-algebra'
    cases=[
        ('sparse_boundary',r18,'review/sparse_boundary_check.rs','results/sparse-boundary.json',None),
        ('sparse_repair',r18,'review/sparse_repair_check.rs','results/sparse-repair.json',None),
        ('moment',r16,'prototype/src/moment_audit.rs','results/moment-audit.json',None),
        ('allocator',r16,'prototype/src/allocator_audit.rs','results/allocator-audit.csv','results/allocator-audit.txt'),
        ('permutation',r16,'prototype/src/permutation_audit.rs','results/origin/permutation-relaxation.json',None),
        ('homogeneous',r16,'reviews/homogeneous/homogeneous_core_audit.rs','reviews/homogeneous/homogeneous-core-results.json',None),
        ('three_full_center',r16,'reviews/homogeneous/three_full_center_audit.rs','reviews/homogeneous/three-full-center-results.json',None),
        ('rank_star',r16,'reviews/homogeneous/rank-star-independent.rs','reviews/homogeneous/rank-star-independent-results.json',None),
        ('terminal_rank',r16,'reviews/rank-theorem/final_rank_collision_audit.rs','reviews/rank-theorem/final-rank-collision-results.json',None),
    ]
    output=[]
    for name,root,source,expected,stderr in cases:
        binary=here/('.tree-replay-'+name)
        command=[str(args.rustc),'--edition=2024','-C','opt-level=1',str(root/source),'-o',str(binary)]
        build=subprocess.run(command,capture_output=True,check=True,timeout=45)
        run=subprocess.run([str(binary)],capture_output=True,check=True,timeout=45)
        same=run.stdout==(root/expected).read_bytes()
        assert same,(name,'stdout differs')
        if stderr: assert run.stderr==(root/stderr).read_bytes(),(name,'stderr differs')
        output.append({'name':name,'source':source,'expected_output':expected,'source_sha256':digest((root/source).read_bytes()),
                       'stdout_sha256':digest(run.stdout),'stderr_sha256':digest(run.stderr),'stdout_bytes':len(run.stdout),
                       'replay_byte_equal':same,'build_argv':command,'binary_sha256':digest(binary.read_bytes()),
                       'build_stderr':build.stderr.decode(),'exit_code':run.returncode})
    result={'schema':1,'compiler_path':str(args.rustc),'compiler':subprocess.check_output([str(args.rustc),'-Vv'],text=True),
            'script_sha256':digest(Path(__file__).read_bytes()),'certificates':output,'rup':rup(r16),
            'meaning':'same-source exact replay plus separate new algebra/geometry checker; no timing experiments'}
    print(json.dumps(result,indent=2))
