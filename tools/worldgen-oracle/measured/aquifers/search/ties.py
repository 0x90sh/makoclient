"""Blocks with two or more nearest centres at the same distance: which one is shown? Every order of the three loops (each up or down),
first or last one kept; also the higher / lower number of each coordinate of the centre."""
import itertools
from lev2 import *
z=np.load('reach.npz'); code=z['code'].astype(np.int32); x0,y0,z0=-32,1290,-32
C,B=centres(SEED,x0,x0+code.shape[2],y0,y0+code.shape[0],z0,z0+code.shape[1]); I,D=nearest4(C,np.array(B),x0,y0,z0,code.shape[2],code.shape[0],code.shape[1]); F=C.reshape(-1,3); n=len(F)
one=D[...,0]<D[...,1]; o=I[...,0][one]; k=code[one]; order=np.lexsort((k,o)); oo,kk=o[order],k[order]; best={}
st=np.r_[0,np.nonzero(np.diff(oo)|np.diff(kk))[0]+1]; ln=np.diff(np.r_[st,len(oo)]); tot=np.bincount(o,minlength=n)
for s,l in zip(st,ln):
    c=int(oo[s])
    if l>best.get(c,(0,0))[0]: best[c]=(int(l),int(kk[s]))
cc=np.full(n,-1)
for c,(l,q) in best.items():
    if l==tot[c] and l>200: cc[c]=q
gy,gz=C.shape[1],C.shape[2]; T=[]
for y,zz,x in np.argwhere(~one):
    q=[int(i) for i,d in zip(I[y,zz,x],D[y,zz,x]) if d==D[y,zz,x,0]]; c=[cc[i] for i in q]
    if -1 in c or len(set(c))<len(c) or len(q)>3: continue
    if code[y,zz,x] not in c: print('shows none of them',x,y,zz); continue
    T.append((q,c.index(code[y,zz,x])))
print('tie blocks that can tell',len(T),'with three',sum(len(q)==3 for q,_ in T))
box=lambda i:(i//(gy*gz),i//gz%gy,i%gz); out=[]
for perm in itertools.permutations(range(3)):
    for sg in itertools.product((1,-1),repeat=3):
        w=sum(min(range(len(q)),key=lambda a:tuple(sg[e]*box(q[a])[e] for e in perm))!=s for q,s in T); out.append((w,'box order '+''.join('xyz'[e] for e in perm),'up/down',tuple(sg[e] for e in perm),'first is shown'))
out.sort(key=lambda t:t[0]); print(*out[:6],sep='\n')
