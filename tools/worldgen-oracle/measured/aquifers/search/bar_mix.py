"""Empty next to a level; different fluids; always with the third centre far."""
import numpy as np
from bar_g import T
def parts(nm):
    t=T[nm].astype(int); D=t[:,3:7]; return t,T[nm+'_lo'],T[nm+'_hi'],D,t[:,7:11],t[:,11:15],t[:,1],1-(D[:,1]-D[:,0])/25
if __name__=='__main__':
    for nm in('se','sehigh','ls'):
        t,lo,hi,D,L,K,y,g=parts(nm); q=(D[:,2]-D[:,0]>48)&(g>0)&((L[:,0]<-9000)!=(L[:,1]<-9000))&(y>=-54); a,b=lo[q]/g[q],hi[q]/g[q]; M=np.maximum(L[q,0],L[q,1]); d=M-y[q]; print(nm,'blocks',q.sum(),'levels',np.unique(M))
        u,i=np.unique(np.stack([M,d],1),axis=0,return_inverse=True); i=i.ravel(); A=np.zeros(len(u)); np.maximum.at(A,i,a); B=np.full(len(u),np.inf); np.minimum.at(B,i,b); print('   crossing',int((A>=B).sum()),' level - y : strength',' '.join(f'{r}/{e}:{x:.2f}-{z:.2f}' for (r,e),x,z in list(zip(u,A,B))[::7])[:1500])
        for off in(0,.5,1): print('   4/3 (level - y -',off,'): wrong',int(((a>np.maximum(0,(d-off)*4/3)+1e-9*(1+d))|(b<np.maximum(0,(d-off)*4/3)-1e-9*(1+abs(d)))).sum()))
    t,lo,hi,D,L,K,y,g=parts('lava'); q=(D[:,2]-D[:,0]>48)&(g>0)&(K[:,0]!=K[:,1])&(L[:,0]>-9000)&(L[:,1]>-9000); a,b=lo[q]/g[q],hi[q]/g[q]; L=L[q]; y=y[q]; lava=np.where(K[q,0]==2,L[:,0],L[:,1]); wat=np.where(K[q,0]==1,L[:,0],L[:,1]); print('lava next to marker',q.sum(),'lava levels',lava.min(),lava.max(),'marker',wat.min(),wat.max())
    hiL,loL=np.maximum(lava,wat),np.minimum(lava,wat)
    for n,c in(('under both',y<loL),('between',(y>=loL)&(y<hiL)),('over both',y>=hiL)):
        if c.any(): print('  ',n,c.sum(),'stone',(a[c]>0).sum(),'one strength for all: between',a[c].max(),'and',b[c].min()); 
    c=(y>=hiL); d=y-hiL
    for e in range(0,8): w=c&(d==e); print('   ',e,'over the higher level:',w.sum(),'between',a[w].max() if w.any() else '',b[w].min() if w.any() else '')
