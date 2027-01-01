"""32-bit numbers: a path with each group of numbers in 32 or 64 bits."""
import itertools; from core import *
F=np.float32
@nb.njit(cache=True)
def path32(G,ox,oz,low,x,y,z,turn0,rot,w,d,n,th,hrf,ys,vdf,vcf,S,bits):
    F=np.float32
    def r(v,k): return float(F(v)) if bits>>k&1 else v
    px=float(x);py=float(y);pz=float(z); a=turn0; b=rot; ta=0.; tb=0.; off=np.zeros((41,41),np.bool_); c0=(x>>4)-20; d0=(z>>4)-20
    for i in range(n):
        s=s_(r(r(math.pi,0)*float(F(i)),0)/float(F(n)),S); c=1-abs(r(1-r(r(float(F(i))/float(F(n)),1)*2,1),1)) 
        f=r(r(.25*d[i,0],2)+.75,2); size=1.5+r(s*th,3); Rh=r(size*hrf,4) if bits>>4&1 else size*hrf; 
        vf=r(vdf+r(vcf*r(c,1),5),5); V=size*ys; V=r(V,6)*vf; V=r(V,6)*f; V=r(V,6)
        k=c_(b,S); px+=r(c_(a,S)*k,7); pz+=r(s_(a,S)*k,7); py+=s_(b,S)
        lim2=(th+18.)**2+(n-i)**2
        b=r(b*r(.7,8),8); b=r(b+r(tb*r(.05,8),8),8); a=r(a+r(ta*r(.05,8),8),8); tb=r(tb*r(.8,8),8); ta=r(ta*.5,8)
        tb=r(tb+r(r(r(d[i,1]-d[i,2],8)*d[i,3],8)*2,8),8); ta=r(ta+r(r(r(d[i,4]-d[i,5],8)*d[i,6],8)*4,8),8)
        if d[i,7]<.25: continue
        for u in range(41):
            for v in range(41):
                if (px-(c0+u)*16-8)**2+(pz-(d0+v)*16-8)**2>lim2: off[u,v]=True
        section(G,ox,oz,low,px,py,pz,Rh,V,w,1e18,S,1,off,c0,d0)
def world32(st,R_,n,bits,th=1.,hrf=1.,ys=1.,vdf=1.,vcf=0.,rot=0.,y=100,low=-64,H=384):
    G=np.zeros((R_*32,R_*32,H),bool)
    for a in st: path32(G,-R_*16,-R_*16,low,a[2],y,a[3],float(np.float32(np.float32(a[4])*np.float32(2*math.pi))),float(F(rot)),np.asarray(a[5],np.float32),np.asarray(a[6]),n,th,hrf,ys,vdf,vcf,SIN,bits)
    return G
if __name__=='__main__':
    st={s:paths(s,.3,26,1000,8) for s in(0,1)}; K=dict(hrf=4.,ys=2.); T=[(1,'n5',5,{}),(0,'th3',3,dict(th=4.,vcf=2.)),(0,'th4',4,dict(th=4.,vcf=2.))]
    B=[real(f'sections-s{s}',s,d,24) for s,d,_,_ in T]; names=['sine angle','tent','d1 part','size','half width','factor','half height','step','angles']
    def go(bits): return [diff(world32(st[s],24,n,bits,**K,**k),b)[:2] for (s,_,n,k),b in zip(T,B)]
    print('all 64',go(0),'all 32',go(511),flush=True)
    for i in range(9): print('only',names[i],go(1<<i),'| all but',go(511^1<<i),flush=True)
