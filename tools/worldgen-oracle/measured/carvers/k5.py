import sys,csv,collections; import numpy as np; from rule import chunk_random; from k1 import *; T=r'E:\mako\notes\wave1\sources-carvers\tables'
s=int(sys.argv[1]); D=[r for r in csv.DictReader(open(T+r'\k2-draws.csv')) if int(r['seed'])==s]; PC={q['key']:q for q in pieces(f'cave_states-s{s}',s,'m1000')}
X=[]
for r in D:
    q=PC[r['outline']]; y=int(q['lo'][1])+int(r['start_above_lowest']); p=q['q']; p=p[abs(p[:,1]-y)<=2]
    if not len(p): continue
    g=chunk_random(s,0,int(r['cx']),int(r['cz'])); v=[g.next(31) for _ in range(700)]; X.append((int(r['cx'])*16,int(r['cz'])*16,int(r['draw_of_height'])-1,v,p))
print('pieces with blocks at the height of their start',len(X))
def val(v,f): return (v*16)>>31 if f=='fraction' else ((v*f)>>31 if f&-f==f else v%f)
def score(ax,other=None):
    o=[]
    for k in range(-6,7):
        if k==0: continue
        for f in ['fraction']+list(range(2,33)):
            n=0
            for cx,cz,d,v,p in X:
                if d+k<0: continue
                w=(cx if ax==0 else cz)+val(v[d+k],f); m=abs(p[:,ax*2]-w)<=2
                if other: m&=abs(p[:,0]-(cx+val(v[d+other[0]],other[1])))<=2
                else: 
                    c=cz if ax==0 else cx; m&=(p[:,2-ax*2]>=c-2)&(p[:,2-ax*2]<c+18)
                n+=m.any()
            o.append((n,k,f))
    o.sort(key=lambda q:-q[0]); return o[:5]
a=score(0); print('x',a); print('z with that x',score(1,(a[0][1],a[0][2])))
