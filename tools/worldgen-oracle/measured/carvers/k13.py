import sys,pickle,math,collections; import numpy as np; from k11 import *; from lcg import *; from t13 import DIR
def first(job,s,dim,hr,R_=16,A=None):
    W=real(job,s,dim,R_,low=-512,H=1024); o=[]
    for c,j,x,y,z,flag,d,wide in A:
        if flag or max(abs(x),abs(z))>240 or any((a[2],a[4])!=(x,z) and max(abs(a[2]-x),abs(a[4]-z))<30 and abs(a[3]-y)<14 for a in A): continue
        a,b=DIR((d[0]>>7)/2**24); r=1.5*hr; g=np.arange(-int(r)-3,int(r)+4); X,Z=np.meshgrid(g,g,indexing='ij'); X=X+.5;Z=Z+.5
        q=lambda k:np.hypot(X-k*a,Z-k*b); m=(q(1)<.70*r)&(q(2)>1.02*r)&(q(3)>1.02*r) if hr>1 else (q(1)<.72*r)&(q(2)>1.0*r)&(q(3)>1.0*r)
        m=(q(1)<.745*r-.02)&(q(2)>.745*r+.12)&(q(3)>.745*r+.12)
        if not m.any(): continue
        ix=np.argwhere(m); v=[bool(W[x+256+i+g[0],z+256+k+g[0],y+512] ) or bool(W[x+256+i+g[0],z+256+k+g[0],y+513]) for i,k in ix]
        if all(v) or not any(v): o.append((not any(v),d,wide,len(v),(s,dim,c,j)))
        else: o.append((None,d,wide,len(v),(s,dim,c,j)))
    return o
if __name__=='__main__':
    O=[]
    for s in(0,1): O+=first(f'cave_states-s{s}',s,'m1000',1,A=starts(s))
    print('starts with an answer',sum(q[0] is not None for q in O),'mixed',sum(q[0] is None for q in O),'missing',sum(q[0] is True for q in O))
    pickle.dump(O,open('k13.pkl','wb'))
