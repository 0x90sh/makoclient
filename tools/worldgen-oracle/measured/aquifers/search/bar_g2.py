"""(g1, g2, g4) Is the strength a part g(D2 - D1) times a part of height and levels? First without a formula for g, then kinds."""
import numpy as np
from bar_g import groups
def inter(key,lo,hi):
    k,g=np.unique(key,axis=0,return_inverse=True); g=g.ravel(); a=np.zeros(len(k)); np.maximum.at(a,g,lo); b=np.full(len(k),np.inf); np.minimum.at(b,g,hi); return k,a,b
S={nm:tuple(w[groups(nm)[0][:,0]<=30] for w in groups(nm)) for nm in('ll0','se','sehigh')}
# g without a formula: bounds for g(u) / g(1) from every height where both are known
lo=np.zeros(30); hi=np.full(30,np.inf)
for nm,(k,a,b,c) in S.items():
    key=k[:,1:]; kk,g=np.unique(key,axis=0,return_inverse=True); g=g.ravel(); A=np.full((len(kk),31),np.nan); B=A.copy(); A[g,k[:,0]]=a; B[g,k[:,0]]=b
    for u in range(25):
        with np.errstate(all='ignore'): lo[u]=np.nanmax(np.r_[lo[u],A[:,u]/B[:,1]]); hi[u]=np.nanmin(np.r_[hi[u],B[:,u]/A[:,1]])
if __name__=='__main__': print('g(u)/g(1) between:',' '.join(f'{u}:{lo[u]:.4f}-{hi[u]:.4f}' for u in range(25)),'| crossing',int((lo[:25]>hi[:25]).sum()))
kinds={}
for E in np.arange(24.1,30,.1): 
    for p in(.5,1,1.5,2,3): kinds[f'(1 - u/{E:.1f})^{p}']=(lambda E,p:lambda u:np.maximum(0,1-u/E)**p)(E,p)
    kinds[f'1 - (u/{E:.1f})^2']=(lambda E:lambda u:np.maximum(0,1-(u/E)**2))(E)
for s in(3,5,8,12): kinds[f'exp(-u/{s})']=(lambda s:lambda u:np.exp(-u/s))(s)
res=[]
for n,f in kinds.items():
    bad=0
    for nm,(k,a,b,c) in S.items():
        g=f(k[:,0].astype(float)); ok=g>1e-9; bad+=int((a[~ok]>0).sum()); _,x,y=inter(k[ok,1:],a[ok]/g[ok],b[ok]/g[ok]); bad+=int((x>=y).sum())
    res.append((bad,n))
res.sort(); __name__=='__main__' and print('groups of height and levels without one common second part:',*res[:6],sep='\n  ')
# g4: swapped levels
for nm,(k,a,b,c) in S.items():
    g=1-k[:,0]/25; kk=np.stack([k[:,1],np.minimum(k[:,2],k[:,3]),np.maximum(k[:,2],k[:,3])],1); _,x,y=inter(kk,a/g,b/g); print(nm,'nearer and further swapped: groups',len(x),'crossing',int((x>=y).sum()),'median width',float(np.median((y/np.maximum(x,1e-9))[x>0])))
