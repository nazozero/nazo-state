"""Base-only RUP derivations with separately replayed unit-reason certificates.
No decisions, branching, SAT solving, or previously added cuts are used.
"""
import collections, datetime, hashlib, json, pathlib
ROOT=pathlib.Path(__file__).resolve().parent

def require(condition,message):
    if not condition: raise ValueError(message)

def sha(path): return hashlib.sha256(path.read_bytes()).hexdigest()

def read_cnf(path):
    lines=path.read_text().splitlines()
    header=lines[0].split();require(len(header)==4 and header[:2]==['p','cnf'],'bad header')
    variables,count=map(int,header[2:]);clauses=[]
    for line in lines[1:]:
        values=list(map(int,line.split()))
        require(values and values[-1]==0 and all(0<abs(x)<=variables for x in values[:-1]),'bad clause')
        clauses.append(tuple(values[:-1]))
    require(len(clauses)==count,'wrong clause count')
    return variables,tuple(clauses)

def compile_base(variables,clauses):
    normalized=[];tautologies=[];occurrences=collections.defaultdict(list);units=[]
    for index,clause in enumerate(clauses):
        distinct=tuple(dict.fromkeys(clause));values=set(distinct)
        taut=any(-literal in values for literal in distinct)
        normalized.append(distinct);tautologies.append(taut)
        if not taut:
            for literal in distinct:occurrences[literal].append(index)
            if len(distinct)==1:units.append((distinct[0],index))
    return variables,tuple(normalized),tuple(tautologies),dict(occurrences),tuple(units)

def derive_rup(compiled,cut):
    variables,clauses,tautologies,occurrences,units=compiled
    # Every call starts from the same base and completely fresh mutable state.
    require(len(set(cut))==len(cut) and all(0<x<=variables for x in cut),'cuts must be distinct positive literals')
    assumptions=[-literal for literal in cut]
    assigned=[0]*(variables+1)
    remaining=[len(clause) for clause in clauses]
    satisfied=list(tautologies)
    queue=collections.deque([(literal,None) for literal in assumptions]+list(units))
    trail=[];events=0
    def result(conflict):
        return {'rup':conflict is not None,'assumptions':assumptions,'unit_steps':trail,
                'conflict_clause':None if conflict is None else conflict+1,
                'propagated_literals':len(trail),'queue_events':events,
                'assigned_variables':sum(value!=0 for value in assigned)}
    for index,clause in enumerate(clauses):
        if not clause:return result(index)
    while queue:
        literal,reason=queue.popleft();events+=1
        variable=abs(literal);value=1 if literal>0 else -1
        if assigned[variable]:
            if assigned[variable]==value:continue
            require(reason is not None,'contradictory cut assumptions unsupported')
            return result(reason)
        assigned[variable]=value
        if reason is not None:trail.append([literal,reason+1])
        for index in occurrences.get(literal,()):satisfied[index]=True
        for index in occurrences.get(-literal,()):
            if satisfied[index]:continue
            remaining[index]-=1
            if remaining[index]==0:return result(index)
            if remaining[index]==1:
                unassigned=[x for x in clauses[index] if assigned[abs(x)]==0]
                require(len(unassigned)==1,'unit propagation invariant failed')
                queue.append((unassigned[0],index))
    return result(None)

def replay_rup(variables,original_clauses,cut,proof):
    # This verifier uses no occurrence table, remaining counter or propagator.
    # Each reason is checked directly against the original immutable input.
    require(proof['rup'] is True,'not a claimed RUP derivation')
    require(proof['assumptions']==[-literal for literal in cut],'assumptions differ from negated proposed clause')
    assigned={}
    for literal in proof['assumptions']:
        require(0<abs(literal)<=variables,'assumption out of range')
        value=literal>0
        require(abs(literal) not in assigned or assigned[abs(literal)]==value,'inconsistent assumptions')
        assigned[abs(literal)]=value
    def false(literal):
        return abs(literal) in assigned and assigned[abs(literal)]!=(literal>0)
    for literal,reason in proof['unit_steps']:
        require(0<abs(literal)<=variables and abs(literal) not in assigned,'unit is invalid or already assigned')
        require(1<=reason<=len(original_clauses),'reason out of range')
        clause=original_clauses[reason-1]
        require(literal in clause,'unit absent from reason')
        require(all(other==literal or false(other) for other in clause),'reason is not unit under prior assignments')
        assigned[abs(literal)]=literal>0
    conflict=proof['conflict_clause']
    require(isinstance(conflict,int) and 1<=conflict<=len(original_clauses),'invalid final conflict index')
    require(all(false(literal) for literal in original_clauses[conflict-1]),'final clause is not falsified')
    return True

def self_controls():
    cases=[(2,[(1,2),(-1,2)],(2,),True),
           (2,[(1,2)],(1,),False),
           (1,[],(1,),False),
           (1,[(1,)],(1,),True),
           (2,[(1,1,2),(-1,2)],(2,),True),
           (1,[(1,-1)],(1,),False),
           (1,[()],(1,),True),
           (1,[(1,),(-1,)],(),True)]
    records=[]
    for variables,clauses,cut,expected in cases:
        clauses=tuple(tuple(c) for c in clauses);proof=derive_rup(compile_base(variables,clauses),cut)
        require(proof['rup']==expected,'self-control verdict mismatch')
        if expected:replay_rup(variables,clauses,cut,proof)
        records.append({'variables':variables,'clauses':clauses,'cut':cut,'expected_rup':expected,'observed_rup':proof['rup']})
    base=((1,2),(-1,2));cut=(2,);good=derive_rup(compile_base(2,base),cut)
    for mutation in ['extra-assumption','wrong-unit','wrong-conflict']:
        bad=json.loads(json.dumps(good))
        if mutation=='extra-assumption':bad['assumptions'].append(1)
        elif mutation=='wrong-unit':bad['unit_steps'][0][0]=-1
        else:bad['conflict_clause']=999
        rejected=False
        try:replay_rup(2,base,cut,bad)
        except ValueError:rejected=True
        require(rejected,'replay accepted malformed derivation')
    return {'known_cases':records,'malformed_derivations_rejected':['extra-assumption','wrong-unit','wrong-conflict']}

def main():
    controls=self_controls()
    base_path=ROOT/'base-rank-m4.cnf';aug_path=ROOT/'cuts-m4-d1.cnf';cuts_path=ROOT/'m4-d1-added-clauses.rup'
    variables,base=read_cnf(base_path);aug_variables,aug=read_cnf(aug_path)
    cut_lines=[tuple(map(int,line.split())) for line in cuts_path.read_text().splitlines()]
    require(all(line and line[-1]==0 for line in cut_lines),'bad cut terminator')
    cuts=tuple(line[:-1] for line in cut_lines)
    require(variables==aug_variables==1053 and len(base)==31579 and len(cuts)==145,'unexpected frozen instance')
    require(aug==base+cuts,'augmented formula is not exactly base plus proposed cuts')
    require(sha(base_path)=='1755edca6b0c1a484f74c2656c79737be251985ae9188923569eb627b9cd7353','wrong base formula hash')
    compiled=compile_base(variables,base)
    traces=[];per_cut=[]
    for index,cut in enumerate(cuts,1):
        proof=derive_rup(compiled,cut)
        replayed=replay_rup(variables,base,cut,proof) if proof['rup'] else False
        family='coverage' if index<=49 else 'homogeneous-full' if index<=97 else 'homogeneous-partial'
        traces.append({'cut_index':index,'family':family,'cut':cut,'proof':proof})
        per_cut.append({'cut_index':index,'family':family,'literals':len(cut),'rup':proof['rup'],
                        'reason_trail_replayed':replayed,'propagated_literals':proof['propagated_literals'],
                        'conflict_clause':proof['conflict_clause'],'queue_events':proof['queue_events']})
    trace_path=ROOT/'rup-traces.json';trace_path.write_text(json.dumps(traces,separators=(',',':'))+'\n')
    report={'utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'base_only':True,
            'fresh_assignments_for_each_cut':True,'sat_search_used':False,'previous_cuts_used_as_assumptions':False,
            'base_cnf_sha256':sha(base_path),'augmented_cnf_sha256':sha(aug_path),'cuts_sha256':sha(cuts_path),
            'script_sha256':sha(pathlib.Path(__file__)),'trace_sha256':sha(trace_path),'controls':controls,
            'cut_count':len(cuts),'all_rup':all(row['rup'] for row in per_cut),
            'all_reason_trails_replayed':all(row['reason_trail_replayed'] for row in per_cut),
            'failed_cut_indices':[row['cut_index'] for row in per_cut if not row['rup']],
            'total_propagated_literals':sum(row['propagated_literals'] for row in per_cut),
            'per_cut':per_cut}
    (ROOT/'rup-results.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps({key:report[key] for key in ['base_only','cut_count','all_rup','all_reason_trails_replayed','failed_cut_indices','total_propagated_literals','base_cnf_sha256','augmented_cnf_sha256','cuts_sha256','trace_sha256']},indent=2))

if __name__=='__main__':main()
