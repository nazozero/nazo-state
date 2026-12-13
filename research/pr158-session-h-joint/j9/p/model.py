"""Bounded SC model of the per-field slow-reader hand-off. No timing or platform claims.
Open/close transitions are serialized. Split is permitted despite no actual contention.
An eager close and a following reopen can preempt any writer or optimistic reader.
"""
from functools import lru_cache
import json
MASK, CLOSED = 15, 8
def check(variant, slot_ids=(0,1), changes=(1,-1), initial=1):
    transitions = ('start','open0','open1','hold0','hold1','merge','end') * 2
    sample = []
    @lru_cache(None)
    def visit(t, epoch, base, slots, held, writers, step, start, bad, truth):
        # Track an optimistic reader only. Locked readers at the final load
        # in an even epoch have no pending writes outside the primary.
        if t == len(transitions) and all(x==19 for x in writers) and step==3:
            assert all(x==CLOSED for x in slots) and truth==base
            return 1,0
        total=reject=0
        def nxt(nt=t, e=epoch, b=base, loc=slots,h=held,w=writers,r=step,v=start,x=bad,y=truth):
            nonlocal total,reject
            a,z=visit(nt,e,b&MASK,loc,h&MASK,w,r,v,x,y&MASK)
            total+=a
            reject+=z
        if step==0:
            nxt(r=1,v=epoch)
        elif step==1:
            nxt(r=2,x=truth!=base)
        elif step==2:
            optimistic = (epoch & 1)==0 and (start==epoch if variant=='guard' else
                  (start & 1)==0 if variant=='flag' else True)
            if optimistic and bad:
                if not sample: sample.append(dict(phase=t,begin=start,end=epoch,states=writers))
                reject+=1
            else: nxt(r=3)
        if t<len(transitions):
            op=transitions[t]
            if op=='start':
                assert base==truth
                nxt(t+1,epoch+1)
            elif op.startswith('open'):
                idx=int(op[-1])
                assert slots[idx]==CLOSED
                u=list(slots)
                u[idx]=0
                nxt(t+1,loc=tuple(u))
            elif op.startswith('hold'):
                idx=int(op[-1]); u=list(slots)
                assert u[idx]!=CLOSED
                u[idx]=CLOSED
                nxt(t+1,loc=tuple(u),h=held+slots[idx])
            elif op=='merge':
                assert (base+held)&MASK==truth
                nxt(t+1,b=base+held,h=0)
            elif op=='end':
                assert base==truth
                nxt(t+1,epoch+1)
        for i,pc in enumerate(writers):
            if pc==19: continue
            idx=slot_ids[i]
            change=changes[i]
            w=list(writers)
            if pc==-1:
                w[i]=16 if epoch&1 else 18
                nxt(w=tuple(w))
            elif pc==16:
                w[i]=slots[idx]
                nxt(w=tuple(w))
            elif pc==18:
                w[i]=19
                nxt(w=tuple(w),b=base+change,y=truth+change)
            else:
                # A failure (including weak CAS failure) spills the delta once.
                w[i]=18
                nxt(w=tuple(w))
                value=(pc+change)&MASK
                if pc!=CLOSED and value!=CLOSED and pc==slots[idx]:
                    u=list(slots);u[idx]=value
                    w[i]=19
                    nxt(loc=tuple(u),w=tuple(w),y=truth+change)
        return total,reject
    ok,bad=visit(0,0,initial,(CLOSED,CLOSED),0,(-1,-1),0,-1,False,initial)
    size=visit.cache_info().currsize
    visit.cache_clear()
    assert ok and ((bad==0)==(variant=='guard')),(variant,ok,bad)
    print(json.dumps(dict(check=variant,slots=slot_ids,changes=changes,states=size,full=ok,
                          invalid_prefixes=bad,example=sample)))
for case in ((0,1),(0,0)):
    for delta in ((1,-1),(7,1),(8,-1),(1,-9)):
        for method in ('guard','flag','final_only'):
            check(method,case,delta,10)
