"""What each centre holds: level and fluid, from the blocks whose nearest centre is the only nearest one."""
from common import *; import numba as nb
nb.set_num_threads(4)
def pos(x,y,z):
    i32=lambda v:(v+(1<<31))%(1<<32)-(1<<31)
    l=i32(3129871*x)^(116129781*z)^y; f=(l*l*42317861+l*11)&M64; f=f-(1<<64) if f>>63 else f; return (f>>16)&M64
_c={}
def centre(seed,X,Y,Z):
    k=(seed,X,Y,Z)
    if k not in _c:
        g=_c.get(seed)
        if g is None: g=named(seed,'minecraft:aquifer'); g=_c[seed]=(g.long(),g.long())
        r=Xo(g[0]^pos(X,Y,Z),g[1]); _c[k]=(X*16+r.int(10),Y*12+r.int(9),Z*16+r.int(10))
    return _c[k]
def centres(seed,x0,x1,y0,y1,z0,z1):
    """All centres of boxes that touch the range (one box more on each side): array [bx,by,bz] -> x,y,z and first box."""
    B=[(a//s-2,(b-1)//s+2) for a,b,s in((x0,x1,16),(y0,y1,12),(z0,z1,16))]
    return np.array([[[centre(seed,X,Y,Z) for Z in range(B[2][0],B[2][1]+1)] for Y in range(B[1][0],B[1][1]+1)] for X in range(B[0][0],B[0][1]+1)],np.int64),[b[0] for b in B]
@nb.njit(parallel=True,cache=True)
def nearest4(C,B,x0,y0,z0,nx,ny,nz):
    """For each block (y,z,x) the four nearest centres (flat index) and squared distances, over the boxes of window.py (x, z: (p-5)//16 + 0..1; y: (p+1)//12 - 1..1)."""
    I=np.empty((ny,nz,nx,4),np.int32); D=np.empty((ny,nz,nx,4),np.int32); gx,gy,gz=C.shape[:3]
    for yi in nb.prange(ny):
        for zi in range(nz):
            for xi in range(nx):
                x,y,z=x0+xi,y0+yi,z0+zi; bx,by,bz=(x-5)//16-B[0],(y+1)//12-B[1],(z-5)//16-B[2]
                i4=np.full(4,-1); d4=np.full(4,1<<30)
                for a in range(max(0,bx),min(gx,bx+2)):
                    for b in range(max(0,by-1),min(gy,by+2)):
                        for c in range(max(0,bz),min(gz,bz+2)):
                            d=(C[a,b,c,0]-x)**2+(C[a,b,c,1]-y)**2+(C[a,b,c,2]-z)**2
                            for q in range(4):
                                if d<d4[q]:
                                    for r in range(3,q,-1): d4[r]=d4[r-1]; i4[r]=i4[r-1]
                                    d4[q]=d; i4[q]=(a*gy+b)*gz+c; break
                for q in range(4): I[yi,zi,xi,q]=i4[q]; D[yi,zi,xi,q]=d4[q]
    return I,D
def volume(path,lo=None,hi=None):
    z=load(path); pal=[str(s).split(':')[1].replace('[level=0]','').replace('lava[','air[').split('[')[0] for s in z['palette']]; ch=z['chunks']; y0=int(z['min_y']); b=z['blocks']
    lo=y0 if lo is None else lo; hi=y0+b.shape[1] if hi is None else hi; b=b[:,lo-y0:hi-y0]
    code={'air':0,'glass':1,'water':1,'lava':2,'stone':3}; lut=np.array([code[p] for p in pal],np.uint8); cx,cz=ch[:,0].min(),ch[:,1].min()
    v=np.full((hi-lo,(np.ptp(ch[:,1])+1)*16,(np.ptp(ch[:,0])+1)*16),9,np.uint8)
    for n,c in enumerate(ch): a,e=(c[1]-cz)*16,(c[0]-cx)*16; v[:,a:a+16,e:e+16]=lut[b[n]]
    return v,(int(cx)*16,lo,int(cz)*16)
def levels(v,I,D,ncent,y0):
    """Per centre: highest fluid block, lowest air block above..., fluid kind, counts; only blocks with one nearest centre, no stone."""
    own=I[...,0]; one=(D[...,0]<D[...,1])&(v<3); y=np.broadcast_to(np.arange(v.shape[0])[:,None,None]+y0,v.shape)
    o=own[one]; b=v[one]; yy=y[one]
    top=np.full(ncent,-9999); np.maximum.at(top,o[b>0],yy[b>0]); low=np.full(ncent,9999); np.minimum.at(low,o[b==0],yy[b==0])
    nw=np.bincount(o[b==1],minlength=ncent); nl=np.bincount(o[b==2],minlength=ncent); na=np.bincount(o[b==0],minlength=ncent)
    return top,low,nw,nl,na
