import numba as nb
from readpos import *
@nb.njit(parallel=True,cache=True)
def sc(nzs_t,nzs_o,amp,f,fac,XS,YS,ZS,up,w):
    """|value| over one border: gap between the largest |v| of glass and the smallest of lava, over all dimensions together."""
    a,m=XS.shape; b=YS.shape[0]; S=np.empty((a,b),np.int32)
    for i in nb.prange(a):
        v=np.empty(m)
        for j in range(b):
            for k in range(m): v[k]=abs(fac[w[k]]*value(nzs_t[w[k]],nzs_o[w[k]],amp[w[k]],f[w[k]],XS[i,k],YS[j,k],ZS[i,k]))
            o=np.argsort(v); c=0
            for k in range(m): c+=not up[k]
            best=c
            for k in o:
                c+=1 if up[k] else -1
                best=min(best,c)
            S[i,j]=best
    return S
