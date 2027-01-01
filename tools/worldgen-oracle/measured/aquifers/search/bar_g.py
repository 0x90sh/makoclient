"""(g) Strength of a pair, enclosed by groups of equal D2 - D1, height, levels and fluids; the third centre far away."""
import numpy as np,sys
T=np.load('E:/mako/notes/wave1/sources-aquifers/tables/bar2.npz')
def groups(nm,far=48,same_fluid=True):
    t=T[nm].astype(int); lo,hi=T[nm+'_lo'],T[nm+'_hi']; D=t[:,3:7]; L=t[:,7:11]; K=t[:,11:15]; q=(D[:,2]-D[:,0]>far)&((L[:,0]!=L[:,1])|(K[:,0]!=K[:,1]))
    if same_fluid: q&=(K[:,0]==K[:,1])|(L[:,0]<-9000)|(L[:,1]<-9000)
    key=np.stack([D[:,1]-D[:,0],t[:,1],L[:,0],L[:,1],K[:,0],K[:,1]],1)[q]; k,g,c=np.unique(key,axis=0,return_inverse=True,return_counts=True); g=g.ravel(); a=np.zeros(len(k)); np.maximum.at(a,g,lo[q]); b=np.full(len(k),np.inf); np.minimum.at(b,g,hi[q]); return k,a,b,c
if __name__=='__main__':
    for nm in('ll0','se','ll'):
        k,a,b,c=groups(nm); print(nm,'groups',len(k),'blocks',c.sum(),'contradiction in a group',int((a>=b).sum()),'median width',float(np.median((b/np.maximum(a,1e-9))[a>0])))
    k,a,b,c=groups('ll0'); print('ll0: nearer centre at 60 and 100: strength by height for D2-D1 = 1')
    for L1,L2 in((60,100),(100,60)):
        for u in(1,13):
            q=(k[:,0]==u)&(k[:,2]==L1)&(k[:,3]==L2); print(' ',L1,L2,'u',u,' '.join(f'{y}:{lo:.3f}-{hi:.3f}' for y,lo,hi in zip(k[q,1],a[q],b[q])))
