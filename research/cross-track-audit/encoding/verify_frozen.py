#!/usr/bin/env python3
"""Read-only scientific revalidation of pinned #3/#16/#18 artifacts.
No old candidate module is imported; no hardware timing matrix is rerun.
"""
import argparse
import csv
import hashlib
import itertools as it
import json
import math
from collections import Counter, defaultdict
from pathlib import Path
from statistics import median


def read_csv(p):
    with p.open() as f:
        return list(csv.DictReader(f))


def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def close(a, b, tolerance=1e-8):
    assert math.isclose(float(a), float(b), rel_tol=1e-10, abs_tol=tolerance), (a, b)


def k4_audit(root):
    p = root / 'results/theory/origin-k4-construction.json'
    witness = json.loads(p.read_text())
    states = [tuple(s) for s in witness['selected_states']]
    visible = {tuple(-1 if k < 0 else k // 2 for k in s) for s in states}
    assert len(visible) == len(states) == 151
    by_set = defaultdict(list)
    for s in states:
        keys = frozenset(k for k in s if k >= 0)
        assert len(keys) == sum(k >= 0 for k in s)
        by_set[keys].append(s)
    required = {frozenset(k) for n in range(5) for k in it.combinations(range(6), n)}
    assert set(by_set) == required
    counter = Counter()
    for s in states:
        old = {k for k in s if k >= 0}
        for inserted in [False, True]:
            if inserted and len(old) == 4:
                continue
            for k in (set(range(6)) - old if inserted else old):
                target = old | {k} if inserted else old - {k}
                survivors = old if inserted else target
                best = min(sum(s.index(x) != t.index(x) for x in survivors)
                           for t in by_set[frozenset(target)])
                assert best <= 1
                counter[best] += 1
    assert sum(counter.values()) == 846
    return {'sha256': sha(p), 'states': len(states), 'logical_sets': len(required),
            'requests': sum(counter.values()), 'minimum_moves_histogram': dict(counter)}


def rank_geometry():
    full = list(it.permutations(range(4)))
    part = list(it.permutations(range(4), 3))
    dist = lambda a,b: sum(x != y for x,y in zip(a,b))
    delete = lambda p,j: p[:j] + p[j+1:]
    near = {p: {q for q in part if dist(p,q) <= 1} for p in part}
    pairs = Counter()
    for a,b in it.combinations(part, 2):
        d = dist(a,b)
        common = near[a] & near[b]
        if d == 1:
            assert common == {a,b}
        if d == 2:
            assert len(common) <= 1
        if d == 3:
            assert not common
        pairs[(d, len(common))] += 1
    cores = []
    e = (0,1,2,3)
    for second in full:
        if second == e:
            continue
        pair = (e, second)
        eligible = {p for p in part if all(any(dist(p,delete(f,j)) <= 1 for f in pair)
                                          for j in range(4))}
        if eligible and all(any(dist(p,delete(f,j)) <= 1 for p in eligible)
                            for f in pair for j in range(4)):
            cores.append({'full': second, 'partial': sorted(eligible)})
    assert {tuple(c['full']) for c in cores} == {(0,1,3,2),(0,2,1,3),(1,0,2,3)}
    assert all(len(c['partial']) == 2 for c in cores)
    # Section 5, every full state that can delete into the whole fixed star.
    star = near[(0,1,2)]
    compatible = [f for f in full if all(any(dist(delete(f,j),p) <= 1 for p in star) for j in range(4))]
    assert compatible == [(0,1,3,2),(0,3,1,2)]
    terminal = []
    for a,b in it.product(full, repeat=2):
        p010 = near[delete(b,0)] & near[delete(a,3)]
        p101 = near[delete(a,0)] & near[delete(b,3)]
        if len(p010) < 2 or len(p101) < 2:
            continue
        assert len(p010) == len(p101) == 2
        f0110 = {f for f in full if all(any(dist(delete(f,j),p) <= 1 for p in p010) for j in [1,2])}
        f0100 = {f for f in full if all(any(dist(delete(f,j),p) <= 1 for p in p010) for j in [2,3])}
        assert len(f0110) == 2
        available = f0100 - f0110 - {a}
        assert len(available) <= 1
        terminal.append([a,b])
    assert len(terminal) == 24
    return {'partial_pair_cases': sum(pairs.values()),
            'distance_common_center_histogram': {str(k):v for k,v in sorted(pairs.items())},
            'two_full_homogeneous_cores': cores, 'fixed_star_compatible_full': compatible,
            'alternating_pair_cases': 576, 'terminal_pairs': len(terminal),
            'scope': 'independent coordinate facts, plus manuscript hand review; not a full proof kernel'}


def lagrange(xs, ys, p):
    n = len(xs)
    if not n:
        return []
    a = [[pow(x,k,p) for k in range(n)] + [y] for x,y in zip(xs,ys)]
    for i in range(n):
        pivot = next(j for j in range(i,n) if a[j][i])
        a[i],a[pivot] = a[pivot],a[i]
        inv = pow(a[i][i],-1,p)
        a[i] = [(t*inv)%p for t in a[i]]
        for j in range(n):
            if j != i:
                v = a[j][i]
                a[j] = [(x-v*y)%p for x,y in zip(a[j],a[i])]
    return [a[i][-1] for i in range(n)]


def evaluate(cs,x,p):
    return sum(c*pow(x,k,p) for k,c in enumerate(cs))%p


def root_poly(xs,p):
    out = [1]
    for x in xs:
        fresh = [0]*(len(out)+1)
        for k,v in enumerate(out):
            fresh[k] = (fresh[k] - x*v)%p
            fresh[k+1] = (fresh[k+1]+v)%p
        out = fresh
    return out


def polynomial_audit():
    p = 17
    states = additions = removals = retags = tuning = 0
    for n in range(4):
        for xs in it.combinations(range(p),n):
            P = root_poly(xs,p)
            for ys in it.permutations([1,2,3],n):
                states += 1
                q = lagrange(xs,ys,p)
                assert all(evaluate(q,x,p)==y for x,y in zip(xs,ys))
                if n < 3:
                    for x in set(range(p))-set(xs):
                        for y in set([1,2,3])-set(ys):
                            scale = ((y-evaluate(q,x,p))*pow(evaluate(P,x,p),-1,p))%p
                            repaired = [((q[k] if k<n else 0)+scale*P[k])%p for k in range(n+1)]
                            assert repaired == lagrange(xs+(x,),ys+(y,),p)
                            additions += 1
                for removed in range(n):
                    left_x = xs[:removed]+xs[removed+1:]
                    left_y = ys[:removed]+ys[removed+1:]
                    D = root_poly(left_x,p)
                    repaired = [(q[k]-q[-1]*D[k])%p for k in range(n-1)]
                    assert repaired == lagrange(left_x,left_y,p)
                    removals += 1
                    for new_y in set([1,2,3])-set(ys):
                        scale = ((new_y-ys[removed])*pow(evaluate(D,xs[removed],p),-1,p))%p
                        repaired = [(q[k]+scale*D[k])%p for k in range(n)]
                        fresh_y = list(ys); fresh_y[removed] = new_y
                        assert repaired == lagrange(xs,fresh_y,p)
                        retags += 1
                # Direct c,x enumeration, no inverse-histogram implementation.
                counts = [sum(((evaluate(q,x,p)+c*evaluate(P,x,p))%p) in ys for x in set(range(p))-set(xs)) for c in range(p)]
                assert sum(counts) == (p-n)*n
                if n:
                    assert min(counts) <= n-1
                else:
                    assert counts == [0]*p
                tuning += len(counts)
    assert states == 4948
    xs,ys,p = (0,1,3),(1,2,3),251
    q,P = lagrange(xs,ys,p),root_poly(xs,p)
    counts = [sum(((evaluate(q,x,p)+c*evaluate(P,x,p))%p) in ys for x in set(range(p))-set(xs)) for c in range(p)]
    assert q == [1,43,209] and counts[0] == 3 and counts[1] == 6 and counts[13] == 0
    assert counts.index(min(counts)) == 13 and sum(counts)==744
    return dict(states=states, additions=additions, removals=removals, representative_changes=retags,
                tuning_coefficients=tuning, nonlinear_251_fixture={'Q':q,'F0':counts[0],'F1':counts[1],'first_min':13,'checksum':sum(counts)})


def numerical_layout(root):
    summaries=[]
    raw_total=0
    for stem in ['dictionary','read-confirmation']:
        rows = read_csv(root/f'results/{stem}.csv')
        groups = defaultdict(list)
        fields=['tier','backend','scenario','n','iterations','warmup_iterations','cpu']
        for row in rows:
            close(row['ns_per_op'],int(row['elapsed_ns'])/int(row['operations']),1e-6)
            assert row['checksum']==row['expected_checksum']
            groups[tuple(row[f] for f in fields)].append(row)
        for row in read_csv(root/f'results/{stem}-summary.csv'):
            group=groups[tuple(row[f] for f in fields)]
            nums=[float(r['ns_per_op']) for r in group]
            assert int(row['trials'])==len(group)==5
            close(row['median_ns_per_op'],median(nums),1e-6)
            close(row['min_trial_ns_per_op'],min(nums),1e-6)
            close(row['max_trial_ns_per_op'],max(nums),1e-6)
        raw_total+=len(rows)
        summaries.append({'name':stem,'rows':len(rows),'cells':len(groups)})
    engines=read_csv(root/'results/engine-controls.csv')
    for r in engines:
        assert int(r['errors'])==0 and r['invariant_ok']=='True'
        close(r['ops_per_second'],int(r['successful'])/float(r['seconds']))
    return {'matrices':summaries,'engine_control_rows':len(engines),'total':raw_total+len(engines),
            'scope':'aggregate arithmetic, stored expected checksums, summary reproduction; source/methodology reviewed separately'}


def mix(x):
    mask=(1<<64)-1
    x^=x>>30; x=(x*0xbf58476d1ce4e5b9)&mask
    x^=x>>27; x=(x*0x94d049bb133111eb)&mask
    return x^(x>>31)


def numerical_algebra(root):
    folder=root/'results/diagnostic-01'
    manifest=json.loads((folder/'environment.json').read_text())
    assert sha(folder/'trials.csv')==manifest['trials_sha256']
    assert sha(folder/'processes.csv')==manifest['processes_sha256']
    rows=read_csv(folder/'trials.csv')
    groups=defaultdict(list); trials=defaultdict(list); expected={}
    fields=['backend','occupancy','pages','mode','workload']
    m64=(1<<64)-1
    absent=0x6b19485df03128ac
    for r in rows:
        n=int(r['pages'])*int(r['occupancy']); seed=int(r['seed']); key=(n,seed)
        if key not in expected:
            reads=manifest['read_ops']; rotations=manifest['rotate_ops']
            assert reads%(2*n)==0
            cycle_sum=n*(n-1)//2
            stride=(mix(seed+7)|1)&(n-1)
            values=[(i+stride)&(n-1) for i in range(n)]
            overwrite=0
            for step in range(min(reads,65536)):
                i=(step*stride)&(n-1)
                overwrite=(overwrite+values[i])&m64
                values[i]=mix((values[i]+step+1)&m64)
            rotation=sum(values[(step*stride)&(n-1)] for step in range(rotations))&m64
            expected[key]={'construction':0,'drop':0,
                           'hit':(cycle_sum*(reads//n))&m64,
                           'dependent_hit':(cycle_sum*(reads//n))&m64,
                           'miss':(absent*reads)&m64,
                           'mixed':((reads//(2*n))*cycle_sum+absent*(reads//2))&m64,
                           'overwrite':overwrite,'rotate':rotation}
        assert int(r['checksum'])==expected[key][r['workload']],r
        close(r['ns_per_op'],int(r['elapsed_ns'])/int(r['operations']))
        assert int(r['errors'])==0
        groups[tuple(r[f] for f in fields)].append(r)
        trials[int(r['trial'])].append(r)
    for r in read_csv(folder/'summary.csv'):
        g=groups[tuple(r[f] for f in fields)]
        vals=[int(x['elapsed_ns'])/int(x['operations']) for x in g]
        assert len(g)==int(r['repetitions'])==5
        center=median(vals)
        for f,v in [('median_ns_per_op',center),('min_ns_per_op',min(vals)),('max_ns_per_op',max(vals)),('mad_ns_per_op',median(abs(x-center) for x in vals))]:
            close(r[f],v)
    life={}
    for r in read_csv(folder/'lifecycle.csv'):
        g=trials[int(r['trial'])]
        assert len(g)==8 and len({x['workload'] for x in g})==8
        total=sum(int(x['elapsed_ns']) for x in g)
        assert total==int(r['lifecycle_ns'])
        life[(r['backend'],r['occupancy'],r['pages'],r['mode'],r['seed'])]=total
    life_groups=defaultdict(list)
    for k,v in life.items(): life_groups[k[:-1]].append((k[-1],v))
    for r in read_csv(folder/'lifecycle_summary.csv'):
        values=[v for _,v in life_groups[tuple(r[f] for f in fields[:-1])]]
        for f,v in [('median_lifecycle_ns',median(values)),('min_lifecycle_ns',min(values)),('max_lifecycle_ns',max(values)),('mad_lifecycle_ns',median(abs(x-median(values)) for x in values))]:
            close(r[f],v)
    controls=['scalar','swar','residue_swar','hashbrown','guarded_polynomial']
    wins=Counter(); life_ratios=defaultdict(list)
    for r in read_csv(folder/'comparisons.csv'):
        suffix=tuple(r[f] for f in fields[1:])
        vals={x['seed']:float(x['ns_per_op']) for x in groups[(r['candidate'],)+suffix]}
        best=min(controls,key=lambda b:median(float(x['ns_per_op']) for x in groups[(b,)+suffix]))
        ref={x['seed']:float(x['ns_per_op']) for x in groups[(best,)+suffix]}
        ratios=[v/ref[s] for s,v in vals.items()]
        assert r['strongest_control']==best
        close(r['ratio_of_medians'],median(vals.values())/median(ref.values()))
        close(r['median_paired_ratio'],median(ratios))
        assert int(r['paired_wins'])==sum(v<1 for v in ratios)
        wins[r['candidate']]+=int(float(r['ratio_of_medians'])<1)
    for r in read_csv(folder/'lifecycle_comparisons.csv'):
        suffix=tuple(r[f] for f in fields[1:-1])
        vals=dict(life_groups[(r['candidate'],)+suffix])
        best=min(controls,key=lambda b:median(v for _,v in life_groups[(b,)+suffix]))
        ref=dict(life_groups[(best,)+suffix])
        ratio=median(vals.values())/median(ref.values())
        assert r['strongest_consistent_control']==best
        close(r['ratio_of_medians'],ratio)
        close(r['median_paired_ratio'],median(vals[s]/ref[s] for s in vals))
        assert int(r['paired_wins'])==sum(vals[s]<ref[s] for s in vals)
        life_ratios[r['candidate']].append(ratio)
    return {'rows':len(rows),'independently_regenerated_digests':len(rows),'distinct_value_traces':len(expected),
            'phase_cells':len(groups),'phase_comparisons':256,'lifecycle_trials':len(life),'lifecycle_cells':len(life_groups),
            'lifecycle_comparisons':32,'phase_median_wins':dict(wins),
            'lifecycle_ratio_ranges':{k:[min(v),max(v)] for k,v in life_ratios.items()},
            'unaccounted_by_timed_lifecycle':'oracle/trace generation and warmup are intentionally outside timing, not application total cost',
            'isolation':'not established; diagnostic only'}


if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('frozen',nargs='?',type=Path,default=Path(__file__).resolve().parents[4]/'frozen')
    args=parser.parse_args()
    a=args.frozen/'3/research/data-layout'; b=args.frozen/'18/research/number-theory-algebra'
    result={'schema':1,'source_sha256':sha(Path(__file__)),'k4':k4_audit(a),'rank_geometry':rank_geometry(),
            'polynomial':polynomial_audit(),'layout_numbers':numerical_layout(a),'algebra_numbers':numerical_algebra(b)}
    print(json.dumps(result,indent=2,sort_keys=True))
