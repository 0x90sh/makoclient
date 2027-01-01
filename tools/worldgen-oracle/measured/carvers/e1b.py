import numpy as np
from s2 import LISTS,LOW; from rule import *; from lib import *
c=(61234,-70311); G=[]
for s in(0,1):
    k,m=LISTS[0]; P=set(map(tuple,load('states_far',s,f's{k}_{m}')[0]))
    for cx in range(c[0]-7,c[0]+7):
        for cz in range(c[1]-7,c[1]+7):
            r=chunk_random(s,0,cx,cz); r.next(1); x=cx*16+r.int(16); y=LOW+r.int(k)*(m+6); y+=r.int(m); z=cz*16+r.int(16)
            G.append((any((x+i,y+h,z+j) in P for i in range(-4,5) for j in range(-4,5) for h in range(-2,3)),r.s))
em=np.array([not g[0] for g in G]); print('empty',em.sum(),'marked',(~em).sum())
def val(v,n): return (v*n)>>31 if n&-n==n else v%n
def table(S,N):
    s=np.array(S,dtype=np.uint64); out=np.empty((len(S),N),np.int64); a=np.uint64(A); cc=np.uint64(C); mm=np.uint64(M)
    with np.errstate(over='ignore'):
        for i in range(N): s=(s*a+cc)&mm; out[:,i]=(s>>np.uint64(17)).astype(np.int64)
    return out
def search(name,S,N=20000):
    V=table(S,N); E=V[em]; F=V[~em]
    for n in range(2,17):
        q=val(E,n); k=np.nonzero((q==q[:1]).all(0))[0]
        for i in k: print(name,'draw',i+1,f'nextInt({n}) =',q[0,i],'| same in',int((val(F[:,i],n)==q[0,i]).sum()),'of',len(F))
    u=E/2**31; lo,hi=u.min(0),u.max(0); w=np.nonzero((hi<.55)|(lo>.45))[0]
    for i in w: print(name,'draw',i+1,'fraction %.3f to %.3f'%(lo[i],hi[i]),'| same in',int(((F[:,i]/2**31>=lo[i])&(F[:,i]/2**31<=hi[i])).sum()),'of',len(F))
for j in range(12):
    for f in('long','i32','float'):
        S=[]
        for _,s in G:
            r=Random(0); r.s=s
            for _ in range(j): r.next(1)
            v=r.long() if f=='long' else r.i32() if f=='i32' else r.next(24)
            S.append(scramble(v&((1<<64)-1)))
        search(f'Random({f} at draw {j+1}):',S)
print('done')
