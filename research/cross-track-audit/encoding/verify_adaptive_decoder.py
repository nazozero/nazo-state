#!/usr/bin/env python3
"""Independent optimal decision-tree check of the fixed linear decoder claim.
This does not implement graph contraction or minimum cut.
"""
import hashlib
import itertools as it
import json
from functools import lru_cache
from pathlib import Path


def parity(x): return x.bit_count() & 1


def exact_tree(rows, costs, bits, promise_states=None):
    inputs=range(1<<bits)
    # Bitset of inputs on which each actual cell contains one.
    ones=[sum(parity(row & x)<<x for x in inputs) for row in rows]
    target=sum((x&1)<<x for x in inputs)
    inf=sum(costs)+1
    @lru_cache(None)
    def solve(states, available):
        if states & target == 0 or states & ~target == 0: return 0
        answer=inf
        for i in range(len(rows)):
            if not available>>i&1: continue
            left=states & ones[i];right=states & ~ones[i]
            if not left or not right: continue
            worst=max(solve(left,available^(1<<i)),solve(right,available^(1<<i)))
            answer=min(answer,costs[i]+worst)
        return answer
    initial=(1<<(1<<bits))-1 if promise_states is None else promise_states
    answer=solve(initial,(1<<len(rows))-1)
    return None if answer>=inf else answer


def linear_opt(columns,hints,allowed,hint_cost,raw_cost):
    best=None
    for q in range(1<<hints):
        if parity(q&columns[0])!=1: continue
        if any(parity(q&columns[t]) for t in range(1,len(columns)) if t not in allowed): continue
        cost=sum(hint_cost[i] for i in range(hints) if q>>i&1)
        cost+=sum(raw_cost[t] for t in allowed if parity(q&columns[t]))
        best=cost if best is None else min(best,cost)
    return best


def run():
    counts=[]
    for hints,maximum_bits in [(1,4),(2,4),(3,3)]:
        candidates=[g for g in range(1<<hints) if g.bit_count()<=2]
        for bits in range(1,maximum_bits+1):
            checked=feasible=weighted=0
            for first in candidates[1:]:
                for rest in it.product(candidates,repeat=bits-1):
                    columns=(first,)+rest
                    hint_rows=[sum(((g>>i)&1)<<t for t,g in enumerate(columns)) for i in range(hints)]
                    for available in range(1<<(bits-1)):
                        allowed={t for t in range(1,bits) if available>>(t-1)&1}
                        rows=hint_rows+[1<<t for t in sorted(allowed)]
                        for kind in ['unit','zero_and_weighted']:
                            hc=[1 if kind=='unit' else i%3 for i in range(hints)]
                            rc={t:1 if kind=='unit' else (t+1)%3 for t in allowed}
                            costs=hc+[rc[t] for t in sorted(allowed)]
                            a=exact_tree(rows,costs,bits)
                            b=linear_opt(columns,hints,allowed,hc,rc)
                            assert a==b,(hints,bits,columns,allowed,kind,a,b)
                            checked+=1;feasible+=a is not None;weighted+=kind!='unit'
            counts.append(dict(hints=hints,bits=bits,cases=checked,feasible=feasible,weighted_cases=weighted))
    return counts


def boundary_controls():
    # A zero target column cannot be recovered on the full independent domain.
    assert exact_tree([2,2],[1,1],2) is None
    assert linear_opt((0,1),1,{1},[1],{1:1}) is None
    # Parallel forbidden target/other columns are indistinguishable.
    assert exact_tree([3],[1],2) is None
    assert linear_opt((1,1),1,set(),[1],{}) is None
    # Allowing the parallel raw cell restores recovery, but it costs a read.
    assert exact_tree([3,2],[1,4],2)==5
    assert linear_opt((1,1),1,{1},[1],{1:4})==5
    # Restricted promises break the independent-domain inference. Here x0=x1.
    # A zero target column plus the allowed raw x1 now suffices.
    assert exact_tree([2,2],[1,1],2,promise_states=(1<<0)|(1<<3))==1
    assert linear_opt((0,1),1,{1},[1],{1:1}) is None
    return ['zero_target_impossible','parallel_forbidden_impossible',
            'parallel_allowed_charged','restricted_promise_outside_theorem']


if __name__=='__main__':
    print(json.dumps({'schema':1,'source_sha256':hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                      'scope':'exhaustive exact adaptive decision trees versus independent q enumeration; no mincut code shared',
                      'cases':run(),'boundary_controls':boundary_controls()},indent=2))
