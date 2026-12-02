"""Paired within-round medians; equal numbers of acknowledged API calls and bytes supplied."""
import csv
import statistics as st
import sys
from itertools import product

rows = list(csv.DictReader(open(sys.argv[1])))
index = {(int(x['width']),int(x['lanes']), x['format'],x['value'],x['stage'],int(x['round'])):x for x in rows}
assert len(index) == len(rows)
rounds = sorted(set(int(x['round']) for x in rows))
panels = sorted(set((x[0],x[1]) for x in index))
print("width\tlanes\tcomparison\tthroughput_x\tthroughput_range\twins\tcpu_per_op_x\tp95_x\tp99_x\tp999_descriptive_x\treopen_wall_x\tcheckpoint_wall_x\tafter_reopen_wall_x\tfile_bytes_x\tcharged_write_bytes_x")
for w, l in panels:
    for name, a, b in [('v1_bulk/v1_seq',('v1','bulk'),('v1','seq')),('f12_seq/v1_seq',('f12','seq'),('v1','seq')),('f12_bulk/v1_bulk',('f12','bulk'),('v1','bulk')),('f12_bulk/v1_seq',('f12','bulk'),('v1','seq'))]:
        def series(stage,col,reverse=False):
            result=[]
            for r in rounds:
                v=index[w,l,*a,stage,r]; u=index[w,l,*b,stage,r]
                assert v['corpus_sha256']==u['corpus_sha256'] and v['operations']==u['operations']
                x,y=float(v[col]),float(u[col]); result.append(y/x if reverse else x/y)
            return result
        def m(stage,col): return st.median(series(stage,col))
        t=series('write','wall_ns',True)
        print(w,l,name,f'{st.median(t):.4f}',f'{min(t):.4f}..{max(t):.4f}',sum(x>1 for x in t),*[f'{x:.4f}' for x in [m('write','cpu_ns'),m('write','p95_ns'),m('write','p99_ns'),m('write','p999_ns'),m('recover','wall_ns'),m('checkpoint','wall_ns'),m('after','wall_ns'),m('write','file_bytes'),m('write','kernel_write_bytes')]],sep='\t')
