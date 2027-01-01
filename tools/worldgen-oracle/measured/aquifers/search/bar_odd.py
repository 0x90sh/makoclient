"""Blocks that are weaker (or stronger) than the table of (j, t) says; what do they have in common?"""
import numpy as np
from bar_g import T
def expect(j,t): # the straight pieces seen in the table, t = y - mean
    s=t+.5; r=j/2-np.abs(s); return np.where(s>0,np.maximum(0,r*4/3),np.maximum(0,(r+3)*2/3))
if __name__=='__main__':
    for nm in('ll0','ll','ls','se','sehigh'):
        t=T[nm].astype(int); lo,hi=T[nm+'_lo'],T[nm+'_hi']; D=t[:,3:7]; L=t[:,7:11]; K=t[:,11:15]; y=t[:,1]; q=(D[:,2]-D[:,0]>48)&(D[:,1]-D[:,0]<25)&(L[:,0]>-9000)&(L[:,1]>-9000)&(K[:,0]==K[:,1]); e=expect(np.abs(L[:,0]-L[:,1]),y-(L[:,0]+L[:,1])/2)*(1-(D[:,1]-D[:,0])/25)*(L[:,0]!=L[:,1])*(y>=-54); eps=1e-9*(1+e)
        weak=q&(hi<e-eps); strong=q&(lo>e+eps); print(nm,'blocks',q.sum(),'weaker',weak.sum(),'stronger',strong.sum())
        for nme,b in(('weaker',weak),('stronger',strong)):
            if b.any():
                print('   ',nme,'K',np.unique(K[b,0]),'y',y[b].min(),y[b].max(),'y values',dict(zip(*[v.tolist()[:12] for v in np.unique(y[b],return_counts=True)])),'L1',np.unique(L[b,0])[:12],'L2',np.unique(L[b,1])[:12]); print(np.c_[t[b],np.round(lo[b],3),np.round(hi[b],3),np.round(e[b],3)][:5].tolist())
