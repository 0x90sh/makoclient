"""The rules found so far, as a whole: centre -> level and fluid, block -> nearest centre. Barriers are not part of it."""
from lev2 import centres,volume
from readpos import *; from common import *
OFF=[(0,0)]+[(a,-16) for a in(-32,-16,0,16)]+[(a,0) for a in(-48,-32,-16,16)]+[(a,16) for a in(-32,-16,0,16)]
@nb.njit(parallel=True,cache=True)
def owner(C,B,x0,y0,z0,nx,ny,nz):
    I=np.empty((ny,nz,nx),np.int32); gx,gy,gz=C.shape[:3]
    for yi in nb.prange(ny):
        for zi in range(nz):
            for xi in range(nx):
                x,y,z=x0+xi,y0+yi,z0+zi; X,Y,Z=(x-5)//16-B[0],(y+1)//12-B[1],(z-5)//16-B[2]; best=1<<30; arg=-1
                for a in range(X,X+2):
                    for b in range(Y-1,Y+2):
                        for c in range(Z,Z+2):
                            d=(C[a,b,c,0]-x)**2+(C[a,b,c,1]-y)**2+(C[a,b,c,2]-z)**2
                            if d<=best: best=d; arg=(a*gy+b)*gz+c
                I[yi,zi,xi]=arg
    return I
def status(F,sea,surface,flood,spread,lava,erosion,depth,lavan=(64,40,64),limit=-10,under=0):
    """F: centres (n, 3). The entries are functions of (x, y, z) arrays. Returns level (-9999: none) and fluid (1 marker, 2 lava)."""
    x,y,z=F.T; f=lambda g,a,b,c:np.broadcast_to(np.asarray(g(a.astype(float),b.astype(float),c.astype(float)),float),x.shape)
    P=np.array([np.floor(f(surface,(x+a)//4*4,0*y,(z+b)//4*4)) for a,b in OFF]); m=P.min(0)
    top=((P<y+4)&(P+8<sea)).any(0); dark=(f(erosion,x,y,z)<float(np.float32(-.225)))&(f(depth,x,y,z)>float(np.float32(.9))); on=P[0]+8<sea
    u=np.clip((m-y+8)/64,0,1); u=np.where(on,u,1.); lo=-.8+u*(.4- -.8); hi=-.3+u*(.8- -.3); v=f(flood,x,y,z)
    own=np.minimum(40*np.floor_divide(y,40)+20+3*np.floor(f(spread,x//16,y//40,z//16)*10/3),m)
    low=min(-54,sea); world_=np.where(y<low+under,-54,sea)
    far=y-P[0]>20; fires=(P<y+4)&(P+8<sea); first=fires.argmax(0); at=np.take_along_axis(P,first[None],0)[0]+8; at=np.where(far,y,at); top=far|fires.any(0); above=np.where(at<low,-54,sea)
    lev=np.where(top,above,np.where(dark,-9999,np.where(v>hi,world_,np.where(v>lo,own,-9999)))).astype(np.int64)
    kind=np.where(top,np.where(at<low,2,1),np.where((lev<=limit)&(lev>-9999)&(np.abs(f(lava,x//lavan[0],y//lavan[1],z//lavan[2]))>.3)|(y<low+under),2,1))
    return lev,kind
def world(path,seed,sea,keep=None,**e):
    v,(x0,y0,z0)=volume(path); ny,nz,nx=v.shape; C,B=centres(seed,x0,x0+nx,y0,y0+ny,z0,z0+nz); F=C.reshape(-1,3); I=owner(C,np.array(B),x0,y0,z0,nx,ny,nz)
    lev,kind=status(F,sea,**e); y=np.broadcast_to((np.arange(ny)+y0)[:,None,None],v.shape); w=np.where(y<min(-54,sea),2,np.where(y<lev[I],kind[I],0)).astype(np.uint8); return v,w,(x0,y0,z0),I,F,lev
def n(seed,name,c,f,o,flat=False): 
    q=one(seed,name,o); return lambda x,y,z:c+f*many(*q,np.array(x),np.zeros(len(x)) if flat else np.array(y),np.array(z))
const=lambda c:(lambda x,y,z:np.full(len(x),float(c)))
