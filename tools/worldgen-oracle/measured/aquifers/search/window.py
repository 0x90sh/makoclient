"""Which boxes does a block look at? Every window floor((p + s) / size) + lo..hi, x and z alike, y by itself."""
from lev import *
import itertools
exec(open('reach.py').read().split("bad=one")[0].split('from lev import *')[1])
bad=one&(code!=cc[I[...,0]]); J=I[...,0][one]; tot=np.bincount(J,minlength=n); b2=np.bincount(I[...,0][bad],minlength=n); pure=(b2<=.02*np.maximum(tot,1))&(tot>200)
@nb.njit(parallel=True,cache=True)
def run(C,B,cc,pure,code,x0,y0,z0,sx,ax,bx_,sy,ay,by_):
    ny,nz,nx=code.shape; gx,gy,gz=C.shape[:3]; w=np.zeros(ny,np.int64); t=np.zeros(ny,np.int64); tie=np.zeros(ny,np.int64)
    for yi in nb.prange(ny):
        for zi in range(nz):
            for xi in range(nx):
                x,y,z=x0+xi,y0+yi,z0+zi; X,Y,Z=(x+sx)//16-B[0],(y+sy)//12-B[1],(z+sx)//16-B[2]; best=1<<30; arg=-1; eq=False
                for a in range(X+ax,X+bx_+1):
                    for b in range(Y+ay,Y+by_+1):
                        for c in range(Z+ax,Z+bx_+1):
                            if not(0<=a<gx and 0<=b<gy and 0<=c<gz): continue
                            d=(C[a,b,c,0]-x)**2+(C[a,b,c,1]-y)**2+(C[a,b,c,2]-z)**2
                            if d<best: best=d; arg=(a*gy+b)*gz+c; eq=False
                            elif d==best: eq=True
                if arg<0 or not pure[arg]: continue
                if eq: tie[yi]+=1; continue
                t[yi]+=1; w[yi]+=cc[arg]!=code[yi,zi,xi]
    return w.sum(),t.sum(),tie.sum()
BB=np.array(B); res=[]
for (sy,ay,by_) in [(1,-1,1)]:
    for s in range(-9,10):
        for a,b in ((0,1),(-1,0),(-1,1)): res.append((run(C,BB,cc,pure,code,x0,y0,z0,s,a,b,sy,ay,by_),('xz',s,a,b)))
best=min(res,key=lambda r:r[0][0]); print('x and z:',*sorted(res,key=lambda r:r[0][0])[:6],sep='\n  '); _,(_,s,a,b)=best; res=[]
for sy in range(-6,7):
    for ay,by_ in ((-1,1),(0,1),(-1,0),(-1,2),(-2,1),(-2,2)): res.append((run(C,BB,cc,pure,code,x0,y0,z0,s,a,b,sy,ay,by_),('y',sy,ay,by_)))
print('y, every window without a wrong block:',*[r for r in sorted(res,key=lambda r:(r[1][3]-r[1][2])) if r[0][0]==0],sep='\n  ')
print('y, three boxes:',*[r for r in res if r[1][3]-r[1][2]==2],sep='\n  ')
