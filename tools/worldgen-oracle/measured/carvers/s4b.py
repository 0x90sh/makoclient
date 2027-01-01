import itertools,sys,json
import numpy as np
from s4 import data; from lcg import *
FORMS={ # name: (number of constants, function of (x, z, constants))
 '(a) Ax+Bz+C':(3,lambda x,z,k:k[0]*x+k[1]*z+k[2]),
 '(b) Ax^Bz^C':(3,lambda x,z,k:(k[0]*x)^(k[1]*z)^k[2]),
 '(c) (Ax+Bz)^C':(3,lambda x,z,k:(k[0]*x+k[1]*z)^k[2]),
 '(d) (Ax^Bz)+C':(3,lambda x,z,k:((k[0]*x)^(k[1]*z))+k[2]),
 '(d2) (Ax^C)+Bz':(3,lambda x,z,k:((k[0]*x)^k[2])+k[1]*z),
 '(d3) Ax+(Bz^C)':(3,lambda x,z,k:k[0]*x+((k[1]*z)^k[2])),
 '(e) Ax+Bz+Dxz+C':(4,lambda x,z,k:k[0]*x+k[1]*z+k[3]*x*z+k[2]),
 '(e2) Ax+Bz+Dxx+Ezz+C':(5,lambda x,z,k:k[0]*x+k[1]*z+k[3]*x*x+k[4]*z*z+k[2]),
 '(e3) Axx^Bz^C':(3,lambda x,z,k:(k[0]*x*x)^(k[1]*z)^k[2]),
 '(e4) Ax^Bz^Dxz^C':(4,lambda x,z,k:(k[0]*x)^(k[1]*z)^(k[3]*x*z)^k[2]),
}
def lift(V,n,f,bits=48,cap=4000):
    x=np.array([k[0] for k in V],dtype=np.int64).astype(np.uint64); z=np.array([k[1] for k in V],dtype=np.int64).astype(np.uint64); v=np.array([V[k] for k in V],dtype=np.uint64)
    C=[(0,)*n]
    for b in range(bits):
        m=np.uint64((1<<(b+1))-1); N=[]
        for c in C:
            for e in itertools.product((0,1),repeat=n):
                k=tuple(ci|(ei<<b) for ci,ei in zip(c,e))
                if not ((f(x,z,[np.uint64(q) for q in k])^v)&m).any(): N.append(k)
        if not N: return b,[]
        C=N[:cap]
    return bits,C
if __name__=='__main__':
    np.seterr(over='ignore')
    for name in sys.argv[1:]:
        D=data(name); print(name,len(D),'chunks')
        for fn,(n,f) in FORMS.items():
            best=[]
            for j in range(17):
                for un in(0,1):
                    a,c=jump(-j); V={k:((s*a+c)&M)^(A if un else 0) for k,s in D.items()}
                    b,C=lift(V,n,f,cap=64); best.append((b,len(C),j,un,[tuple(map(hex,q)) for q in C[:4]]))
            best.sort(key=lambda q:-q[0]); print(fn,[(q[0],'back',q[2],'un' if q[3] else 'plain',q[1],q[4]) for q in best[:2]])
