"""Search of the reading point: which (x, z) rule and y rule makes a two-state split follow the noise without exception."""
import numpy as np, numba as nb, itertools
from nfast import *
def rules(maxn=128):
    """(name, n, shift, use): point = c, or q = floor((c + s) / n), used as q, q * n, or q * n + n // 2; s = 0 or n // 2."""
    r=[('centre',1,0,0)]
    for n in range(2,maxn+1):
        for s in {0,n//2}: r+=[('index',n,s,1),('corner',n,s,2),('middle',n,s,3)]
    return r
def apply(rule,c):
    _,n,s,u=rule
    if u==0: return c.astype(float)
    q=np.floor_divide(c+s,n); return (q if u==1 else q*n if u==2 else q*n+n//2).astype(float)
@nb.njit(parallel=True,cache=True)
def score(t,o,amp,f,XS,YS,ZS,up):
    """For all xz rules x y rules: the fewest wrong centres with one border (up: state true above the border), and the border."""
    a,m=XS.shape; b=YS.shape[0]; S=np.empty((a,b),np.int32)
    for i in nb.prange(a):
        v=np.empty(m)
        for j in range(b):
            for k in range(m): v[k]=value(t,o,amp,f,XS[i,k],YS[j,k],ZS[i,k])
            order=np.argsort(v); wrong=0
            for k in range(m): wrong+=not up[k]
            best=wrong
            for k in order:
                wrong+=1 if up[k] else -1
                if wrong<best: best=wrong
            S[i,j]=best
    return S
def search(noise,cx,cy,cz,up,first=160,keep=400,xz=None,yy=None):
    """Two-sided (up or down). Returns [(wrong, xz rule, y rule, low side max, high side min)]."""
    R=rules(); xz=xz or R; yy=yy or R; rng=np.random.default_rng(1); m=len(cx)
    sel=rng.permutation(m); a=sel[up[sel]][:first//2]; b=sel[~up[sel]][:first//2]; q=np.concatenate([a,b])
    X=np.stack([apply(r,cx[q]) for r in xz]); Z=np.stack([apply(r,cz[q]) for r in xz]); Y=np.stack([apply(r,cy[q]) for r in yy])
    S=np.minimum(score(*noise,X,Y,Z,up[q]),score(*noise,X,Y,Z,~up[q])); order=np.argsort(S.ravel())[:keep]; out=[]
    for k in order:
        i,j=divmod(int(k),len(yy)); v=many(*noise,apply(xz[i],cx),apply(yy[j],cy),apply(xz[i],cz)); best=(1<<30,)
        for u,lab in ((up,'above'),(~up,'below')):
            o=np.argsort(v,kind='stable'); w=np.concatenate([[(~u).sum()],(~u).sum()+np.cumsum(np.where(u[o],1,-1))]); c=int(w.argmin())
            best=min(best,(int(w[c]),lab,float(v[o[c-1]]) if c else -9.,float(v[o[c]]) if c<m else 9.))
        out.append((best,xz[i],yy[j]))
    return sorted(out,key=lambda t:t[0][0])
