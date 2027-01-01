"""A7: how the third centre takes part."""
import numpy as np,itertools
from bar_mix2 import parts,h,low,SEA
w=lambda a,b:np.maximum(0,1-(b-a)/25)
data={}
for nm in SEA:
    t,lo,hi,D,L,K,y,g=parts(nm); q=(D[:,2]-D[:,0]<=50)&(y>=low(SEA[nm])); far4=D[:,3]-D[:,0]>50; data[nm]=(D[q],L[q],y[q],lo[q],hi[q],far4[q])
if __name__=='__main__':
    A=[]; 
    for nm,(D,L,y,lo,hi,f4) in data.items():
        q=f4&(L[:,0]==L[:,1])&(L[:,2]!=L[:,0]); hh=h(L[:,0],L[:,2],y); q&=hh>.1; A.append(np.stack([(D[:,1]-D[:,0])[q],(D[:,2]-D[:,0])[q],lo[q]/hh[q],hi[q]/hh[q]],1))
    A=np.concatenate(A); k,g=np.unique(A[:,:2],axis=0,return_inverse=True); g=g.ravel(); a=np.zeros(len(k)); np.maximum.at(a,g,A[:,2]); b=np.full(len(k),np.inf); np.minimum.at(b,g,A[:,3]); print('equal nearest two: groups (D2-D1, D3-D1)',len(k),'crossing',int((a>=b).sum()))
    for u in(0,1,5,12,20,24,25): print(' D2-D1',u,' '.join(f'{int(v)}:{x:.3f}-{z:.3f}' for (p,v),x,z in zip(k,a,b) if p==u and v%4==0))
    cs={'1':lambda a,b,c:1+0*a}
    for r in(1,2,3):
        for s in itertools.combinations(range(3),r):
            n='*'.join(['w12','w13','w23'][i] for i in s); cs[n]=(lambda s:lambda a,b,c:np.prod([(a,b,c)[i] for i in s],axis=0))(s)
            if r>1: cs['min('+n.replace('*',',')+')']=(lambda s:lambda a,b,c:np.min([(a,b,c)[i] for i in s],axis=0))(s)
    res=[]; pre=[]
    for nm,(D,L,y,lo,hi,f4) in data.items():
        q=f4; D,L,y,lo,hi=D[q],L[q],y[q],lo[q],hi[q]; W=(w(D[:,0],D[:,1]),w(D[:,0],D[:,2]),w(D[:,1],D[:,2])); H=(h(L[:,0],L[:,1],y),h(L[:,0],L[:,2],y),h(L[:,1],L[:,2],y)); pre.append((W,H,lo,hi,{n:f(*W) for n,f in cs.items()}))
    print('blocks',sum(len(p[2]) for p in pre))
    for a,b,m in itertools.product(cs,cs,('largest','sum')):
        bad=0
        for W,H,lo,hi,C in pre:
            x,y_,z=W[0]*H[0],C[a]*H[1],C[b]*H[2]; e=np.maximum(np.maximum(x,y_),z) if m=='largest' else x+y_+z; eps=1e-9*(1+e); bad+=int(((hi<e-eps)|(lo>e+eps)).sum())
        res.append((bad,m,'c13 = '+a,'c23 = '+b))
    res.sort(); print(*res[:8],sep='\n')
