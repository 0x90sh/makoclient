import sys,csv
from common import *; from r1 import *; import r1, solve48
from solve48 import build,solve
N=10; T=[]; f=Java(SEED).long()
for i in range(N):
    s=Java(f^(jhash(f'mako:r{i}')&M64)).long(); T.append((s^A)&M48)
T=np.array(T,np.int64); cnt,order=build(T)
tabs=[table(f'r1_legacy_{i}') for i in range(N)]; ch=tabs[0][0]; where={(int(c[0]),int(c[1])):n for n,c in enumerate(ch)}
assert all((t[0]==ch).all() for t in tabs)
def obs(x,y,z):
    i=where[x>>4,z>>4]; return np.array([int(t[1][i,y+64,z&15,x&15]) for t in tabs],np.int64)
P=[(x,0,0) for x in range(-16,32)]+[(0,0,z) for z in range(-16,32)]+[(0,y,0) for y in range(-64,192,3)]+[(0,y,0) for y in range(-8,9)]
for k in range(3,21,2):
    for d in (0,1,2,5,13): P+=[((16<<k)+d,0,0),(0,0,(16<<k)+d)]
P+=[(-(16<<12)+d,0,0) for d in(0,3)]+[(0,0,-(16<<12)+d) for d in(0,3)]
rng=np.random.default_rng(5); keys=list(where)
for _ in range(120):
    c=keys[rng.integers(len(keys))]; P.append((c[0]*16+int(rng.integers(16)),int(rng.integers(-64,192)),c[1]*16+int(rng.integers(16))))
P=list(dict.fromkeys(P)); print(len(P),'positions',flush=True)
w=csv.writer(open('r1_h48.csv','w',newline='')); w.writerow('x y z'.split()+[f'draw_r{i}' for i in range(N)]+['h48_candidates'])
for n,p in enumerate(P):
    u=obs(*p); s=sorted(int(v) for v in solve(T,cnt,order,u).ravel() if v>=0); w.writerow(list(p)+u.tolist()+[' '.join(f'{v:012x}' for v in s)])
    if n<12: print(p,[f'{v:012x}' for v in s],flush=True)
print('done')
