"""The block under a cut top block, in the order in which the paths cut."""
import collections,sys; from order import *; from t22 import grid
CODE=dict(air=0,stone=1,dirt=2,grass_block=3,mycelium=4,podzol=5,coarse_dirt=6,gold_block=7,diamond_block=8,iron_block=9,emerald_block=10,lapis_block=11,water=0,lava=0)
CUTS=np.array([0,1,1,1,1,1,1,0,0,0,0,0],bool)
@nb.njit
def spath(G,ox,oz,low,x,y,z,t0,rot,w,d,n,th,hr,ys,S,top,hold,after,c1x,c1z,pathno):
    """one path in the one chunk (c1x, c1z); top[y-low]: what the surface rule gives under a cut (255 nothing)"""
    px=float(x);py=float(y);pz=float(z);a=t0;b=rot;ta=0.;tb=0.;F=np.float32; flag=np.zeros((16,16),np.int64)
    X,Z,H=G.shape
    for i in range(n):
        s=s_(F(math.pi)*F(i)/F(n),S); sz=1.5+s*th; W=sz*hr; V=sz*ys*(.75+.25*d[i,0]); k=c_(b,S); px+=c_(a,S)*k; pz+=s_(a,S)*k; py+=s_(b,S)
        b=float(F(F(F(b)*F(.7))+F(F(tb)*F(.05)))); a=float(F(F(a)+F(F(ta)*F(.05))))
        tb=float(F(F(F(tb)*F(.8))+F(F(F(F(d[i,1])-F(d[i,2]))*F(d[i,3]))*F(2)))); ta=float(F(F(F(ta)*F(.5))+F(F(F(F(d[i,4])-F(d[i,5]))*F(d[i,6]))*F(4))))
        if d[i,7]<.25: continue
        if (px-c1x*16-8)**2+(pz-c1z*16-8)**2-(n-i)**2>(th+18)**2: return
        for bx in range(max(c1x*16,int(math.floor(px-W))-1),min(c1x*16+15,int(math.floor(px+W))+1)+1):
            for bz in range(max(c1z*16,int(math.floor(pz-W))-1),min(c1z*16+15,int(math.floor(pz+W))+1)+1):
                e=((bx+.5-px)/W)**2+((bz+.5-pz)/W)**2
                if e>=1: continue
                if hold==0: flag[bx&15,bz&15]=0
                for j in range(int(math.floor(py+V)),int(math.floor(py-V))-2,-1):
                    f=w[j-low]; h=(j+.5-py)/V
                    if e*float(f*f)+h*h/6>=1: continue
                    gx,gz,gy=bx-ox,bz-oz,j+1-low; v=G[gx,gz,gy]; isg=v==3 or v==4
                    if isg and not after: flag[bx&15,bz&15]=1
                    if CUTS[v]:
                        G[gx,gz,gy]=0
                        if flag[bx&15,bz&15] and G[gx,gz,gy-1]==2 and top[gy-1]!=255: G[gx,gz,gy-1]=top[gy-1]
                    if isg and after: flag[bx&15,bz&15]=1
def run(ground,top,y,R_=8,s=0,hold=0,after=0,zfirst=0,T=dict(df=.25,th=.5,hrf=2.,ys=.6,rot=0.),p=.08):
    G=np.zeros((R_*32,R_*32,384),np.uint8)
    for h in range(384): G[:,:,h]=ground(h-64)
    tp=np.full(384,255,np.uint8)
    for h in range(384):
        v=top(h-64)
        if v is not None: tp[h]=v
    st=[]
    for cx in range(-R_-8,R_+8):
        for cz in range(-R_-8,R_+8):
            o=one(s,0,cx,cz,p,y,1,T,{}); 
            if o: st.append((cx,cz,o))
    if zfirst: st.sort(key=lambda a:(a[1],a[0]))
    for cx,cz,(x,yy,z,t,v,w,d,n,hr) in st:
        for c1x in range(max(cx-8,-R_),min(cx+8,R_-1)+1):
            for c1z in range(max(cz-8,-R_),min(cz+8,R_-1)+1): spath(G,-R_*16,-R_*16,-64,x,yy,z,t,0.,w,d,n,T['th'],hr[0],T['ys'],SIN,tp,hold,after,c1x,c1z,0)
    return G
C=CODE; flat=lambda top,under=('dirt','dirt','dirt'),low='stone':(lambda y:0 if y>99 else C[top] if y==99 else C[under[98-y]] if y>95 else C[low])
W={'marker':(flat('grass_block'),lambda y:C['gold_block']),'byheight':(flat('grass_block'),lambda y:C[{98:'gold_block',97:'iron_block'}.get(y,'diamond_block')]),'mycelium':(flat('mycelium'),lambda y:C['mycelium']),
 'podzol':(flat('podzol'),lambda y:C['podzol']),'coarse':(flat('grass_block',('coarse_dirt',)*3),lambda y:C['grass_block']),'grass2':(flat('grass_block',('grass_block','dirt','dirt')),lambda y:C['grass_block']),
 'buried':((lambda y:0 if y>99 else {99:1,98:3,97:2,96:2,95:2}.get(y,1)),lambda y:C['stone']),'nothing':(flat('grass_block'),lambda y:None if y<99 else C['grass_block']),'depth':(flat('grass_block'),lambda y:C['gold_block'])}
def compare(d,G,job='skin',s=0):
    R,n=grid(job,d,8); m=np.array([C.get(a,99) for a in n],np.uint8); B=m[R]; x=G!=B; soil=np.isin(G,(2,3,4))&np.isin(B,(2,3,4))&x; return int((x&~soil).sum()),int(soil.sum())
if __name__=='__main__':
    for hold in(0,1):
        for after in(0,1):
            for zf in(0,1):
                print('mark holds for','one section' if not hold else 'the path','| set','before' if not after else 'after','| starts by','x, z' if not zf else 'z, x',{nm+str(i):compare(nm+str(i),run(*W[nm],(99,97)[i],hold=hold,after=after,zfirst=zf)) for nm in W for i in(0,1)},flush=True)
