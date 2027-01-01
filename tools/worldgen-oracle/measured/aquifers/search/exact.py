import sys
sys.path.insert(0,'E:/mako/fresh/aquifers/tools/worldgen-oracle/aquifers')
import probes
from forms import *; from common import *
T=lambda n:np.load(f'st/{n}.npy').astype(int)
obs=[]
for i,(nm,d,v) in enumerate(probes.EXACT_LINES):
    t=T(f'xl{i}'); t=t[t[:,1]==20]; wet=t[:,5]>0; dry=t[:,7]>0
    if nm=='first': a=wet; b=~wet&(t[:,4]<20)
    else: a=wet&(t[:,3]>=20); b=(dry&(t[:,4]==20))
    obs.append((nm,d,v,int(a.sum()),int(b.sum())))
print('value over the border (centres yes, no):',[(o[0][0],o[1],o[2],o[3],o[4]) for o in obs])
for nm,a,b in(('first',-.8,.4),('second',-.3,.8)):
    for k,f in border(a,b).items():
        q=[o for o in obs if o[0]==nm and (o[3]>0)!=(o[4]>0)]; print(nm,k,'wrong with >',sum((o[2]>f(o[1]))!=(o[3]>0) for o in q),'with >=',sum((o[2]>=f(o[1]))!=(o[3]>0) for o in q),'of',len(q))
q=[]
for i,x in enumerate(probes.EXACT_SPREAD):
    t=T(f'xs{i}'); t=t[(t[:,5]>0)&(t[:,7]>0)&(t[:,1]>-40)]; r=np.unique(t[:,4]-40*np.floor_divide(t[:,1],40)-20); q.append((x,r.tolist()))
print(q); print({k:sum(f(x)!=r[0] for x,r in q if r) for k,f in step.items()})
for n in '04 04u 04f 08 08u 08f'.split(): t=T('xf'+n); t=t[t[:,1]>-40]; print('floodedness',n,'level seen',int(((t[:,5]>0)&(t[:,7]>0)).sum()),'all marker',int(((t[:,5]>0)&(t[:,7]==0)).sum()),'dry',int((t[:,5]==0).sum()))
for n in 'p pu pf m mu'.split(): t=T('xa'+n); t=t[(t[:,3]+1==t[:,4])&(t[:,4]<=-10)]; print('lava entry',n,'lava',int((t[:,6]>0).sum()),'marker',int((t[:,5]>0).sum()))
for n in range(8): t=T(f'xc{n}'); t=t[t[:,1]>-42]; print('climate',n,'wet',int((t[:,5]>0).sum()),'dry',int((t[:,5]==0).sum()))
