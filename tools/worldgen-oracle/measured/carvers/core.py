"""A whole world of canyons from the rules found so far; what is still open is an argument."""
import math,os,numpy as np,numba as nb
from fast import paths
from lib import R as RUNS
M48=(1<<48)-1
SIN=np.array([math.sin(i*math.pi*2/65536) for i in range(65536)],dtype=np.float32)
ANG=int(os.environ.get('ANG','1'))
TRIG=3   # bit 0: the product in 64 bits; bit 1: the sum for the cosine in 64 bits
K64=65536/(2*math.pi)
def _make(mode):
    @nb.njit
    def s_(t,S):
        p=float(np.float32(t))*K64 if mode&1 else float(np.float32(t)*np.float32(K64))
        return float(S[int(p)&65535])
    @nb.njit
    def c_(t,S):
        p=float(np.float32(t))*K64 if mode&1 else float(np.float32(t)*np.float32(K64))
        q=p+16384. if mode&2 else float(np.float32(p)+np.float32(16384))
        return float(S[int(q)&65535])
    return s_,c_
s_,c_=_make(int(os.environ.get('TRIG','3')))
@nb.njit(cache=True)
def section(G,ox,oz,low,px,py,pz,Rh,V,w,lim2,S,mode,off,c0,d0):
    """G[x-ox, z-oz, y-low] becomes true; lim2: chunks whose middle is farther than this (squared) stay uncut"""
    X,Z,H=G.shape
    x0=max(int(math.floor(px-Rh))-1,ox); x1=min(int(math.floor(px+Rh))+1,ox+X-1); z0=max(int(math.floor(pz-Rh))-1,oz); z1=min(int(math.floor(pz+Rh))+1,oz+Z-1)
    y0=int(math.floor(py-V))-1; y1=int(math.floor(py+V))
    for x in range(x0,x1+1):
        ex=(x+.5-px)/Rh; cx=((x>>4)<<4)+8-px
        for z in range(z0,z1+1):
            ez=(z+.5-pz)/Rh; e=ex*ex+ez*ez
            if e>=1: continue
            cz=((z>>4)<<4)+8-pz
            if mode==0 and cx*cx+cz*cz>lim2: continue
            if mode==1 and off[(x>>4)-c0,(z>>4)-d0]: continue
            for y in range(max(y0,low),min(y1,low+H-2)+1):
                h=(y+.5-py)/V; f=w[y-low]
                if e*float(f*f)+h*h/6<1: G[x-ox,z-oz,y+1-low]=True
@nb.njit
def path(G,ox,oz,low,x,y,z,turn0,rot,w,d,n,th,hrf,ys,vdf,vcf,centre,reach,mode,off,pd,yd,S,log,far):
    """centre: curve of the centre factor; reach: how the steps left count; pd, yd: (triple, size, carry) of the turns"""
    px=float(x);py=float(y);pz=float(z); a=turn0; b=rot; ta=0.; tb=0.
    off[:]=False; c0=(x>>4)-off.shape[0]//2; d0=(z>>4)-off.shape[1]//2
    for u in range(off.shape[0]):
        for v in range(off.shape[1]):
            e0=abs(c0+u-(x>>4)); e1=abs(d0+v-(z>>4))
            if (far>0 and max(e0,e1)>far) or (far<0 and e0*e0+e1*e1>far*far): off[u,v]=True
    for i in range(n):
        q=i/n; s=s_(np.float32(math.pi)*np.float32(i)/np.float32(n),S)
        if centre==0: c=s
        elif centre==1: c=1-abs(1-2*q)
        elif centre==2: c=4*q*(1-q)
        elif centre==3: c=s*s
        elif centre==4: c=math.sqrt(max(s,0.))
        else: c=1-abs(1-2*q)**.5
        f=.75+.25*d[i,0]; Rh=(1.5+s*th)*hrf[i]; V=(1.5+s*th)*ys*f*(vdf+vcf*c)
        k=c_(b,S); px+=c_(a,S)*k; pz+=s_(a,S)*k; py+=s_(b,S)
        left=n-1-i
        r=th+18.
        if reach==0: lim2=1e18
        elif reach==1: lim2=r*r+left*left
        elif reach==2: lim2=(r+left)**2
        elif reach==3: lim2=r*r+(left+1)**2
        else: lim2=(r+left+1)**2
        if ANG==0:
            b=b*pd[4]+tb*pd[5]; a=a+ta*yd[5]
            tb=tb*pd[3]+(d[i,int(pd[0])]-d[i,int(pd[1])])*d[i,int(pd[2])]*pd[6]; ta=ta*yd[3]+(d[i,int(yd[0])]-d[i,int(yd[1])])*d[i,int(yd[2])]*yd[6]
        else:
            # all in 32 bits; ANG 1: the turns are kept as 2 and 4 times a product and 0.05 of them is added; ANG 2: as 0.1 and 0.2
            F=np.float32; u0,u1,u2,u3,u4,u5=F(d[i,1]),F(d[i,2]),F(d[i,3]),F(d[i,4]),F(d[i,5]),F(d[i,6])
            if ANG==1:
                b=float(F(F(F(b)*F(.7))+F(F(tb)*F(.05)))); a=float(F(F(a)+F(F(ta)*F(.05))))
                tb=float(F(F(F(tb)*F(.8))+F(F(F(u0-u1)*u2)*F(2)))); ta=float(F(F(F(ta)*F(.5))+F(F(F(u3-u4)*u5)*F(4))))
            else:
                b=float(F(F(F(b)*F(.7))+F(tb))); a=float(F(F(a)+F(ta)))
                tb=float(F(F(F(tb)*F(.8))+F(F(F(u0-u1)*u2)*F(.1)))); ta=float(F(F(F(ta)*F(.5))+F(F(F(u3-u4)*u5)*F(.2))))
        log[i,0]=px;log[i,1]=py;log[i,2]=pz
        if d[i,7]<.25 and mode!=2: continue
        if mode>=1:
            for u in range(off.shape[0]):
                for v in range(off.shape[1]):
                    if (px-(c0+u)*16-8)**2+(pz-(d0+v)*16-8)**2>lim2: off[u,v]=True
        if d[i,7]<.25: continue
        section(G,ox,oz,low,px,py,pz,Rh,V,w,lim2,S,min(mode,1),off,c0,d0)
YD=np.array([4,5,6,.5,1,.05,4.]); PD=np.array([1,2,3,.8,.7,1,.1])
def world(st,R_,n,th=1.,hrf=1.,ys=1.,vdf=1.,vcf=0.,rot=0.,y=100,centre=1,reach=3,mode=1,pd=PD,yd=YD,low=-64,H=384,log=None,far=8):
    G=np.zeros((R_*32,R_*32,H),bool); L=np.zeros((4000,3)); off=np.zeros((41,41),bool)
    for a in st:
        w=np.asarray(a[5],dtype=np.float32); d=np.asarray(a[6]); u=a[4]
        path(G,-R_*16,-R_*16,low,a[2],y,a[3],float(np.float32(np.float32(u)*np.float32(2*math.pi))),rot,w,d,n,th,np.full(n,float(hrf)),ys,vdf,vcf,centre,reach,mode,off,pd,yd,SIN,L,far)
    return G
def real(job,s,dim,R_,low=-64,H=384):
    p=np.load(os.path.join(RUNS,job,str(s),dim+'.npz'))['pos']; G=np.zeros((R_*32,R_*32,H),bool); G[p[:,0]+R_*16,p[:,2]+R_*16,p[:,1]-low]=True; return G
def diff(a,b): return int((b&~a).sum()),int((a&~b).sum()),int(b.sum())   # missing, too many, cut in the real world
