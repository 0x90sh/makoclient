"""One rule h for every pair, also empty ones (a very low level) and different fluids? Third centre far."""
import numpy as np
from bar_mix import parts
def h(L1,L2,y):
    j=np.abs(L1-L2).astype(float); s=y+.5-(L1+L2)/2; r=j/2-np.abs(s); return np.where(j==0,0,np.where(s>0,np.maximum(0,r*4/3),np.maximum(0,(r+3)*2/3)))
def low(sea): return min(-54,sea)
SEA=dict(se=100,sehigh=300,ls=100,ll=2031,ll0=2031,lava=-1000)
if __name__=='__main__':
    for nm in SEA:
        t,lo,hi,D,L,K,y,g=parts(nm); q=(D[:,2]-D[:,0]>48)&(g>0); e=h(L[:,0],L[:,1],y)*g*(y>=low(SEA[nm])); eps=1e-9*(1+e)
        for n,c in(('both with a level, same fluid',(L[:,0]>-9000)&(L[:,1]>-9000)&(K[:,0]==K[:,1])),('one empty',(L[:,0]<-9000)!=(L[:,1]<-9000)),('both empty',(L[:,0]<-9000)&(L[:,1]<-9000)),('different fluids',(L[:,0]>-9000)&(L[:,1]>-9000)&(K[:,0]!=K[:,1]))):
            c=c&q; print(nm,n,int(c.sum()),'stone',int((lo[c]>0).sum()),'weaker',int((hi<e-eps)[c].sum()),'stronger',int((lo>e+eps)[c].sum()))
