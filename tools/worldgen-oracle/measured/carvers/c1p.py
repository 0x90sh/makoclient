import numpy as np
from s2 import *; from rule import *; from lib import *
# blind check: every chunk's start, far away
# probability against the draws
from t2 import blobs
ps=(0.01,0.03,0.1,0.3,0.6,0.9)
def near(P,x,z): return any((x+i,y,z+j) in P for i in(-2,-1,0,1,2) for j in(-2,-1,0,1,2) for y in(99,100,101))
res={}
tab=[]
for s in(0,1):
    Pi=[set(map(tuple,load('first-1',s,f'p{i}')[0])) for i in range(6)]
    full=blobs('first-1',s,'tiny11')
    size={}; 
    for b in full:
        for q in b: size[tuple(q)]=(len(b),tuple(b[0]))
    for cx in range(-8,8):
        for cz in range(-8,8):
            r=chunk_random(s,0,cx,cz); d=[]; r0=Random(0)
            r.next(1); x=cx*16+r.int(16); z=cz*16+r.int(16)
            # single marks: no other start within 12 blocks
            tab.append((s,cx,cz,x,z))
pos={}
for s,cx,cz,x,z in tab: pos.setdefault(s,[]).append((x,z))
ok=[]
for s,cx,cz,x,z in tab:
    if min(x,z)<-124 or max(x,z)>123: continue
    if sum((x-a)**2+(z-b)**2<150 for a,b in pos[s])>1: continue
    Pi=[set(map(tuple,load('first-1',s,f'p{i}')[0])) for i in range(6)] if (s not in res) else res[s]; res[s]=Pi
    F=res.setdefault(('full',s),set(map(tuple,load('first-1',s,'tiny11')[0])))
    if not near(F,x,z): continue
    ok.append((s,cx,cz,[near(P,x,z) for P in Pi]))
print('single chunks',len(ok),[sum(o[3][i] for o in ok) for i in range(6)])
for k in range(-3,10):
    for f in('float','double','int10','int100','int1000','int10000'):
        w=0
        for s,cx,cz,on in ok:
            r=chunk_random(s,0,cx,cz)
            if k<0:
                a,c=jump(k); r.s=(r.s*a+c)&M
            else:
                for _ in range(k): r.next(1)
            u=r.float() if f=='float' else r.double() if f=='double' else r.int(int(f[3:]))/int(f[3:])
            w+=sum((u<p)!=o for p,o in zip(ps,on))
        if w<60: print('draw',k+1,f,'wrong',w,'of',6*len(ok))
