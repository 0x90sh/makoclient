"""First looks: what does the strength depend on?"""
import numpy as np
T=np.load('E:/mako/notes/wave1/sources-aquifers/tables/bar1.npz')
for nm in('se','sehigh','ll','ll0','ls','lava'):
    t=np.concatenate([T[nm],T[nm+'_never']]); x,y,z,c=t[:,:4].T; D=t[:,4:8]; L=t[:,8:12]; K=t[:,12:16]; st=c>0
    print('==',nm); 
    same=(L[:,0]==L[:,1])&(L[:,1]==L[:,2])&(K[:,0]==K[:,1])&(K[:,1]==K[:,2]); print(' three nearest equal: stone',int((st&same).sum()),'of',int(same.sum()))
    s12=(L[:,0]==L[:,1])&(K[:,0]==K[:,1]); print(' two nearest equal, third differs: stone',int((st&s12&~same).sum()),'of',int((s12&~same).sum()))
    d=D[:,1]-D[:,0]; e=D[:,2]-D[:,0]; f=D[:,3]-D[:,0]
    print(' stone with D2-D1 max',d[st].max(),'D3-D1 of stone with equal nearest two: max',e[st&s12].max() if (st&s12).any() else None,'; stone with D3-D1 max',e[st].max())
    far=(e>60)&~s12; 
    for a in range(0,40,4):
        q=far&(d>=a)&(d<a+4); 
        if q.any(): print('   D2-D1 %2d..%2d'%(a,a+3),'n',int(q.sum()),'stone share %.3f'%st[q].mean(),'count max',int(c[q].max()),'median',float(np.median(c[q])))
    s=K[:,0]!=K[:,1]; q=s&(L[:,0]>-9000)&(L[:,1]>-9000)
    if q.any(): print(' different fluids: stone',int((st&q).sum()),'of',int(q.sum()),'counts',np.unique(c[q&st],return_counts=True))
