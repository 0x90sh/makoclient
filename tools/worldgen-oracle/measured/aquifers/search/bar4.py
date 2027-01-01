"""Does the fourth centre matter? The rule for three against the blocks where the fourth is near too."""
from bar3 import *
def strength3(D,L,y):
    a,b,c=w(D[:,0],D[:,1]),w(D[:,0],D[:,2]),w(D[:,1],D[:,2]); return np.maximum(a*h(L[:,0],L[:,1],y),np.maximum(a*b*h(L[:,0],L[:,2],y),a*c*h(L[:,1],L[:,2],y)))
if __name__=='__main__':
    for nm,(D,L,y,lo,hi,f4) in data.items():
        for n,q in(('fourth far',f4),('fourth near',~f4),('third and fourth equally far',(D[:,2]==D[:,3]))):
            e=strength3(D[q],L[q],y[q]); eps=1e-9*(1+e); d4=(L[q,3]!=L[q,2]); bad=((hi[q]<e-eps)|(lo[q]>e+eps)); print(nm,n,int(q.sum()),'wrong',int(bad.sum()),'| fourth with another level',int(d4.sum()))
