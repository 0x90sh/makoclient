from lev2 import *
import lev2
@nb.njit(parallel=True,cache=True)
def nn(C,B,x0,y0,z0,nx,ny,nz,sy):
    I=np.empty((ny,nz,nx),np.int32); gx,gy,gz=C.shape[:3]
    for yi in nb.prange(ny):
        if (y0+yi)%12!=10: continue
        for zi in range(nz):
            for xi in range(nx):
                x,y,z=x0+xi,y0+yi,z0+zi; X,Y,Z=(x-5)//16-B[0],(y+sy)//12-B[1],(z-5)//16-B[2]; best=1<<30; arg=-1
                for a in range(X,X+2):
                    for b in range(Y-1,Y+2):
                        for c in range(Z,Z+2):
                            d=(C[a,b,c,0]-x)**2+(C[a,b,c,1]-y)**2+(C[a,b,c,2]-z)**2
                            if d<=best: best=d; arg=(a*gy+b)*gz+c
                I[yi,zi,xi]=arg
    return I
hits={}
for bx in range(0,24):
  for bz in range(0,8):
    x0,z0=bx*128,bz*128
    C,B=centres(SEED,x0,x0+128,-64,384,z0,z0+128); lev2._c.clear(); a=nn(C,np.array(B),x0,-64,z0,128,448,128,1); b=nn(C,np.array(B),x0,-64,z0,128,448,128,2)
    ys=np.arange(448); m=((ys-64)%12==10)[:,None,None]&(a!=b)
    for y,z,x in np.argwhere(m): hits.setdefault(((x0+int(x))>>4,(z0+int(z))>>4),[]).append((x0+int(x),int(y)-64,z0+int(z)))
print(sum(map(len,hits.values())),'blocks in',len(hits),'chunks'); print(sorted(hits.items(),key=lambda t:-len(t[1]))[:12])
