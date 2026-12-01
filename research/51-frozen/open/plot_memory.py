"""Plot per-repetition delivery and qualified tail ratios from the published archive."""
import argparse,json,zipfile
from pathlib import Path
from statistics import median
import matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt
import numpy as np

p=argparse.ArgumentParser(description=__doc__);p.add_argument('archive',type=Path);p.add_argument('output',type=Path);a=p.parse_args()
with zipfile.ZipFile(a.archive) as z: data=json.loads(z.read('run/audit.json'))
assert data['mode']=='memory' and data['recorded']==60
fig,(delivery,tails)=plt.subplots(1,2,figsize=(10.8,4.35),layout='constrained')
colors={'nazo':'#166D60','redis':'#AC453C','valkey':'#3B62A1'}
names={'nazo':'Nazo-State','redis':'Redis','valkey':'Valkey'}
for e in colors:
    rates=[20,60,120,240];ratespos=np.array(rates)
    allv=[[100*r['cutoff']/r['offered'] for r in data['rows'] if r['rate']==k*1000 and r['engine']==e] for k in rates]
    delivery.plot(ratespos,[median(v) for v in allv],marker='o',color=colors[e],label=names[e],lw=2)
    for j,vs in enumerate(allv):
        delivery.vlines(rates[j],min(vs),max(vs),lw=1.2,color=colors[e],alpha=.6)
delivery.set_xticks(rates);delivery.set_xlabel('Offered load (thousands of requests/s)');delivery.set_ylabel('Completed by cutoff (%)')
delivery.set_ylim(65,102);delivery.set_title('Delivery across offered loads',loc='left',fontweight='bold')
delivery.legend(frameon=False,loc='lower left')
for j,k in enumerate([60000,120000]):
    for off,ref in [(-.13,'redis'),(.13,'valkey')]:
        rec=next(r for r in data['paired'] if r['comparator']==ref and r['rate']==k)
        vs=[i['read_e2e_p999'] for i in rec['pairs']]
        tails.scatter(j+off+np.linspace(-.055,.055,len(vs)),vs,s=26,color=colors[ref],alpha=.78,label=names[ref] if j==0 else None)
        tails.hlines(median(vs),j+off-.085,j+off+.085,colors=colors[ref],lw=3)
tails.axhline(1,color='#666666',lw=1)
tails.axhline(1.10,color='#755D10',lw=1,ls='--',label='Review threshold (1.10)')
tails.set_yscale('log');tails.set_xlim(-.45,1.45);tails.set_xticks([0,1],['60','120'])
tails.set_xlabel('Offered load (thousands of requests/s)');tails.set_ylabel('Nazo-State / reference, paired ratio')
tails.set_title('Read end-to-end P99.9',loc='left',fontweight='bold')
tails.legend(frameon=False,loc='upper center',bbox_to_anchor=(.5,-.16),ncol=3,fontsize=8)
for ax in (delivery,tails):
    ax.grid(axis='y',alpha=.15);ax.spines[['top','right']].set_visible(False)
fig.suptitle('Memory service · 8,192 keys · 64-byte values · 80/20 GET/SET',fontweight='bold',fontsize=14)
fig.savefig(a.output,dpi=160,facecolor='white')
