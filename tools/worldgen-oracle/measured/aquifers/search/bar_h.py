"""(g3, g4) The second part: strength / (1 - (D2-D1)/25). Does it depend on the levels only through difference and mean? Table for some differences."""
import numpy as np,warnings; warnings.filterwarnings('ignore')
from bar_g import groups
from bar_g2 import inter
def second(nm):
    k,a,b,c=groups(nm); q=k[:,0]<25; k,a,b=k[q],a[q],b[q]; g=1-k[:,0]/25; return k,a/g,b/g
if __name__=='__main__':
    allk=[];al=[];bl=[]
    for nm in('ll0','ll'):
        k,a,b=second(nm); print(nm,'swapped levels crossing',int((lambda r:(r[1]>=r[2]).sum())(inter(np.stack([k[:,1],np.minimum(k[:,2],k[:,3]),np.maximum(k[:,2],k[:,3])],1),a,b))))
        q=(k[:,2]>-9000)&(k[:,3]>-9000); allk.append(np.stack([np.abs(k[q,2]-k[q,3]),2*k[q,1]-k[q,2]-k[q,3]],1)); al.append(a[q]); bl.append(b[q])
    kk,a,b=inter(np.concatenate(allk),np.concatenate(al),np.concatenate(bl)); print('only difference and 2y - L1 - L2: groups',len(kk),'crossing',int((a>=b).sum()))
    np.savez('bar_h.npz',k=kk,a=a,b=b)
    for j in(1,2,3,6,10,20,40,49,80):
        q=kk[:,0]==j; print('difference',j,':',' '.join(f'{t/2:g}:{x:.3f}-{y:.3f}' for (_,t),x,y in zip(kk[q],a[q],b[q]))[:1800])
