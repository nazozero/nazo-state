import collections, itertools, json, math, pathlib
OUT=pathlib.Path(__file__).resolve().parent
m=4
all_states=[]
for n in range(m+1):
    for positions in itertools.combinations(range(m),n):
        for keys in itertools.permutations(range(2*m),n):
            s=[-1]*m
            for p,k in zip(positions,keys): s[p]=k
            all_states.append(tuple(s))
def norm(s):
    labels={q:i for i,q in enumerate(sorted({k//2 for k in s if k>=0}))}
    return tuple(-1 if k<0 else 2*labels[k//2]+k%2 for k in s)
def visible(s): return tuple(-1 if k<0 else k//2 for k in s)
classes=collections.defaultdict(list)
for s in all_states: classes[norm(s)].append(s)
for s,instances in classes.items():
    r=len({k//2 for k in s if k>=0})
    assert len(instances)==math.comb(m,r)
concrete_contexts=set(); concrete_obligations=0
for s in all_states:
    keys={k for k in s if k>=0}
    for key in range(2*m):
        insert=key not in keys
        if insert and len(keys)==m: continue
        union=sorted({k//2 for k in keys|{key}})
        label={q:i for i,q in enumerate(union)}
        before=tuple(-1 if k<0 else 2*label[k//2]+k%2 for k in s)
        request=2*label[key//2]+key%2
        concrete_contexts.add((before,insert,request)); concrete_obligations+=1
abstract_contexts=set()
for s in classes:
    keys={k for k in s if k>=0}; r=len({k//2 for k in keys})
    for key in keys: abstract_contexts.add((s,False,key))
    if len(keys)<m:
        for key in range(2*r):
            if key not in keys: abstract_contexts.add((s,True,key))
        for gap in range(r+1):
            before=tuple(-1 if k<0 else k+2*(k//2>=gap) for k in s)
            for h in [0,1]: abstract_contexts.add((before,True,2*gap+h))
assert concrete_contexts==abstract_contexts
by_occupancy=[]
for n in range(m+1):
    normalized=[s for s in classes if sum(k>=0 for k in s)==n]
    by_occupancy.append({'occupancy':n,'exact':len(normalized),'visible':len({visible(s) for s in normalized})})
def moved(a,b):
    surviving={k for k in a if k>=0}&{k for k in b if k>=0}
    return sum(a.index(k)!=b.index(k) for k in surviving)
examples=[]
before=(14,-1)
for after in [(6,14),(14,6)]:
    examples.append({'before':before,'after':after,'actual_survivor_moves':moved(before,after),'naive_separate_rank_moves':moved(norm(before),norm(after)),'normalized_before':norm(before),'normalized_after':norm(after)})
assert [(e['actual_survivor_moves'],e['naive_separate_rank_moves']) for e in examples]==[(1,0),(0,1)]
report={'m':m,'concrete_states':len(all_states),'rank_classes':len(classes),'rank_visible_patterns':len({visible(s) for s in classes}),'each_rank_class_size_matches_binomial':True,'concrete_operation_obligations':concrete_obligations,'distinct_union_normalized_operation_contexts':len(concrete_contexts),'direct_all_gap_contexts':len(abstract_contexts),'contexts_identical':True,'star_equivalence_additional_clauses':2*(len(all_states)-len(classes)),'by_occupancy':by_occupancy,'identity_counterexamples':examples}
(OUT/'enumeration-results.json').write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps(report,indent=2))
