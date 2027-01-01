"""Lava: level limit (lv4), reading point and border (lv1, lv2), sea-level centres (lv3); larger spreads."""
from readpos import *; from common import SEED
from common import *
def T(n): return np.load(f'st/{n}.npy')
def vis(t): return ((t[:,5]+t[:,6])>0)&(t[:,7]>0)&(t[:,3]+1==t[:,4])
t=T('lv4'); t=t[vis(t)]; lv,la=t[:,4],t[:,6]>0; gl=t[:,5]>0
print('lv4, lava entry 1: levels seen',lv.min(),lv.max(),'lava up to level',lv[la].max(),'glass from level',lv[gl].min(),'both in one centre',int((la&gl).sum())); 
for a in range(-16,-4): q=lv==a; print('  level',a,'lava',int((q&la).sum()),'glass',int((q&gl).sum()),'cy',(int(t[q,1].min()),int(t[q,1].max())) if q.any() else '')
for nm,fac in (('lv1',1.5),('lv2',8.0),('lv4',8.0)):
    t=T(nm); t=t[vis(t)]; v=fac*many(*one(SEED,f'{nm}_spread',-5),np.floor_divide(t[:,0],16)*1.,np.floor_divide(t[:,1],40)*1.,np.floor_divide(t[:,2],16)*1.); L=40*np.floor_divide(t[:,1],40)+20+3*np.floor(v/.3)
    print(nm,'level rule: wrong',int((L!=t[:,4]).sum()),'of',len(t),'steps from',int((t[:,4]-40*np.floor_divide(t[:,1],40)-20).min()),'to',int((t[:,4]-40*np.floor_divide(t[:,1],40)-20).max()))
R=rules(128)
def lava(names,lim):
    P=[];up=[];w=[];nz=[];fac=[]
    for q,(nm,o,f) in enumerate(names):
        t=T(nm); k=vis(t)&(t[:,4]<=lim); t=t[k]; P.append(t[:,:3]); up.append(t[:,6]>0); w.append(np.full(len(t),q)); nz.append(one(SEED,f'{nm}_lava',o)); fac.append(f)
    P,up,w=map(np.concatenate,(P,up,w)); print('lava search:',len(up),'centres, lava',int(up.sum()))
    from lavasc import sc
    rng=np.random.default_rng(0); s=rng.permutation(len(up))[:500]; args=(np.stack([a[0] for a in nz]),np.stack([a[1] for a in nz]),np.array([a[2] for a in nz]),np.array([a[3] for a in nz]),np.array(fac))
    S=sc(*args,np.stack([apply(r,P[s,0]) for r in R]),np.stack([apply(r,P[s,1]) for r in R]),np.stack([apply(r,P[s,2]) for r in R]),up[s],w[s]); o=np.argsort(S.ravel())[:300]; res=[]
    for k in o:
        i,j=divmod(int(k),len(R)); S2=sc(*args,apply(R[i],P[:,0])[None],apply(R[j],P[:,1])[None],apply(R[i],P[:,2])[None],up,w)[0,0]; res.append((int(S2),R[i],R[j]))
    res.sort(key=lambda r:r[0]); print(*res[:6],sep='\n  '); i,j=res[0][1:]
    v=np.concatenate([np.abs(fac[q]*many(*nz[q],apply(i,P[w==q,0]),apply(j,P[w==q,1]),apply(i,P[w==q,2]))) for q in range(len(nz))]); u=np.concatenate([up[w==q] for q in range(len(nz))]); print('  glass up to',v[~u].max(),'lava from',v[u].min())
if __name__=='__main__':
    lim=int(lv[la].max()); lava((('lv1',-5,1.0),('lv2',-6,1.0)),lim)
    t=T('lv3'); k=(t[:,1]>-54); print('lv3 (sea level -20, all at sea level): centres with glass',int((t[k,5]>0).sum()),'with lava over -54',int(((t[:,6]>0)&(t[:,3]>=-54)).sum()), 'highest fluid',t[t[:,5]>0,3].max())
