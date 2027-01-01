"""(f) Which single number made from D1 and D2 orders the strength, with height and levels held? Only blocks whose third centre is far (D3 - D1 > 48)."""
import numpy as np
T=np.load('E:/mako/notes/wave1/sources-aquifers/tables/bar1.npz')
U={'D2-D1':lambda a,b:b-a,'D2/D1':lambda a,b:b/np.maximum(a,1e-9),'(D2-D1)/(D1+D2)':lambda a,b:(b-a)/(a+b),'d2-d1':lambda a,b:np.sqrt(b)-np.sqrt(a),'D1':lambda a,b:a,'D2':lambda a,b:b,'D1+D2':lambda a,b:a+b,'-D1':lambda a,b:-a,'-D2':lambda a,b:-b}
for nm in('ll0','se','lava'):
    t=T[nm]; x,y,z,c=t[:,:4].T; D=t[:,4:8].astype(float); L=t[:,8:12]; K=t[:,12:16]
    q=(D[:,2]-D[:,0]>48)&(L[:,0]!=L[:,1])&(K[:,0]==K[:,1]); t=t[q]; y=y[q]; c=c[q]; D=D[q]; L=L[q]
    key=np.stack([y,L[:,0],L[:,1]],1); _,g=np.unique(key,axis=0,return_inverse=True); g=g.ravel(); print(nm,'blocks',len(t),'groups of equal height and levels',g.max()+1)
    for k,f in U.items():
        u=np.round(f(D[:,0],D[:,1]),9); o=np.lexsort((u,g)); gg,uu,cc=g[o],u[o],c[o]
        # strength may only fall with u: a block is wrong when it is stronger than the weakest one with a smaller u
        bad=0; same=0; i=0; n=len(o)
        st=np.r_[0,np.nonzero(np.diff(gg))[0]+1,n]
        for a,b in zip(st,st[1:]):
            uq,inv=np.unique(uu[a:b],return_inverse=True); lo=np.full(len(uq),999); np.minimum.at(lo,inv,cc[a:b]); hi=np.zeros(len(uq),int); np.maximum.at(hi,inv,cc[a:b]); same+=int((lo!=hi).sum()); run=np.minimum.accumulate(np.r_[999,lo[:-1]]); bad+=int((cc[a:b]>run[inv]).sum())
        print('   %-16s'%k,'out of order',bad,'| equal u, different strength',same)
