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
