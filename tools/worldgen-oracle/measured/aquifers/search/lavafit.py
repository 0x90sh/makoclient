from readpos import *; from common import SEED
T={k:np.load(f'st/{k}.npy') for k in('rl1','rl2','rl3')}
spec={'rl1':(-6,1.2),'rl2':(-5,1.0),'rl3':(-7,1.0)}
for k,t in T.items():
    f=(t[:,5]+t[:,6]>0)&(t[:,7]>0)&(t[:,3]+1==t[:,4])&(t[:,1]>-40); t=t[f]; lava=t[:,6]>0
    print(k,'level: lava / glass',{int(l):(int((lava&(t[:,4]==l)).sum()),int((~lava&(t[:,4]==l)).sum())) for l in np.unique(t[:,4])[:12]})
import numba as nb
R=rules(128)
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
P=[];up=[];w=[];nz=[]
for q,(k,t) in enumerate(T.items()):
    f=(t[:,1]>-40)&(t[:,1]<0)&((t[:,5]>0)!=(t[:,6]>0))&((t[:,4]<0)|(t[:,7]==0)); 
    if k=='rl3': f&=False
    nz.append(one(SEED,f'{k}_lava',spec[k][0])); t=t[f]; P.append(t[:,:3]); up.append(t[:,6]>0); w.append(np.full(len(t),q)); print(k,len(t),'lava',int((t[:,6]>0).sum()))
P=np.concatenate(P); up=np.concatenate(up); w=np.concatenate(w); args=(np.stack([a[0] for a in nz]),np.stack([a[1] for a in nz]),np.array([a[2] for a in nz]),np.array([a[3] for a in nz]),np.array([spec[k][1] for k in T]))
S=sc(*args,np.stack([apply(r,P[:,0]) for r in R]),np.stack([apply(r,P[:,1]) for r in R]),np.stack([apply(r,P[:,2]) for r in R]),up,w)
o=np.argsort(S.ravel())[:12]; print(len(up),'centres; fewest wrong:'); 
for k in o: i,j=divmod(int(k),len(R)); print('  ',S[i,j],R[i],R[j])
i,j=divmod(int(o[0]),len(R)); best=np.argwhere(S==S.min()); print('equal best',len(best),'xz rules',{R[a] for a,_ in best},'y',sorted({R[b][1] for _,b in best}))
v=np.concatenate([np.abs(spec[k][1]*many(*nz[q],apply(R[i],P[w==q,0]),apply(R[j],P[w==q,1]),apply(R[i],P[w==q,2]))) for q,k in enumerate(T)]); print('glass up to',v[~up].max(),'lava from',v[up].min())
