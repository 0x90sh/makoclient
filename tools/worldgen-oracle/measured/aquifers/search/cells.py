"""Points whose nearest-point regions are the coloured regions of a box of blocks. No supposition about where points lie:
start from the middle of each connected region, push points until every block is nearest to its own, then whole numbers."""
import numpy as np, numba as nb
nb.set_num_threads(4)
@nb.njit(cache=True)
def components(code):
    Y,Z,X=code.shape; lab=np.full(code.shape,-1,np.int32); n=0; stack=np.empty((code.size,3),np.int32); sizes=[]
    for y0 in range(Y):
        for z0 in range(Z):
            for x0 in range(X):
                if lab[y0,z0,x0]>=0: continue
                c=code[y0,z0,x0]; lab[y0,z0,x0]=n; stack[0]=(y0,z0,x0); m=1; s=0
                while m:
                    m-=1; y,z,x=stack[m]; s+=1
                    for d in range(6):
                        a=y+(d==0)-(d==1); b=z+(d==2)-(d==3); e=x+(d==4)-(d==5)
                        if 0<=a<Y and 0<=b<Z and 0<=e<X and lab[a,b,e]<0 and code[a,b,e]==c: lab[a,b,e]=n; stack[m]=(a,b,e); m+=1
                sizes.append(s); n+=1
    return lab,np.array(sizes)
@nb.njit(cache=True)
def nearest(P,w,cell,grid,gs,y,z,x):
    best=1e18; arg=-1; gy,gz,gx=int((y+32)//cell),int((z+32)//cell),int((x+32)//cell)
    for a in range(max(0,gy-2),min(gs[0],gy+3)):
        for b in range(max(0,gz-2),min(gs[1],gz+3)):
            for c in range(max(0,gx-2),min(gs[2],gx+3)):
                for q in range(grid.shape[3]):
                    i=grid[a,b,c,q]
                    if i<0: break
                    d=(P[i,0]-y)**2*w[0]+(P[i,1]-z)**2*w[1]+(P[i,2]-x)**2*w[2]
                    if d<best: best=d; arg=i
    return arg,best
@nb.njit(cache=True)
def grid_of(P,shape,cell):
    gs=(int((shape[0]+64)//cell)+1,int((shape[1]+64)//cell)+1,int((shape[2]+64)//cell)+1)
    g=np.full((gs[0],gs[1],gs[2],24),-1,np.int32)
    for i in range(len(P)):
        a,b,c=int((P[i,0]+32)//cell),int((P[i,1]+32)//cell),int((P[i,2]+32)//cell)
        if not(0<=a<gs[0] and 0<=b<gs[1] and 0<=c<gs[2]): continue
        for q in range(24):
            if g[a,b,c,q]<0: g[a,b,c,q]=i; break
    return g,gs
@nb.njit(cache=True)
def push(P,lab,w,rate,use):
    """One pass: wrong blocks pull their own point and push the nearest one. Returns the number of wrong blocks."""
    g,gs=grid_of(P,lab.shape,12.0); wrong=0; n=len(P); D=np.zeros_like(P); N=np.zeros(n)
    Y,Z,X=lab.shape
    for y in range(Y):
        for z in range(Z):
            for x in range(X):
                i=lab[y,z,x]
                if not use[i]: continue
                j,d=nearest(P,w,12.0,g,gs,y,z,x)
                if j==i: continue
                di=(P[i,0]-y)**2*w[0]+(P[i,1]-z)**2*w[1]+(P[i,2]-x)**2*w[2]
                if di<=d: continue
                wrong+=1
                t=(di-d)
                for k,v in ((0,y),(1,z),(2,x)):
                    D[i,k]+=(v-P[i,k]); D[j,k]-=(v-P[j,k])
                N[i]+=1; N[j]+=1
    for i in range(n):
        if N[i]:
            L=np.sqrt((D[i]**2).sum())
            if L>0: P[i]+=D[i]/L*rate*min(1.0,0.2+N[i]/200)
    return wrong
@nb.njit(cache=True)
def count(P,lab,w,use,box):
    """Wrong blocks (own point strictly further than another) inside a box, and ties."""
    g,gs=grid_of(P,lab.shape,12.0); wrong=0
    for y in range(box[0],box[1]):
        for z in range(box[2],box[3]):
            for x in range(box[4],box[5]):
                i=lab[y,z,x]
                if not use[i]: continue
                j,d=nearest(P,w,12.0,g,gs,y,z,x)
                if j!=i and (P[i,0]-y)**2*w[0]+(P[i,1]-z)**2*w[1]+(P[i,2]-x)**2*w[2]>d+1e-9: wrong+=1
    return wrong
def fit(code,w=(1.,1.,1.),rounds=400,small=60,verbose=True):
    lab,sizes=components(code); use=sizes>=small
    idx=np.cumsum(use)-1; lab=np.where(use[lab],idx[lab],len(idx)).astype(np.int32); n=int(use.sum())
    sel=lab<n; lab[~sel]=n
    yy,zz,xx=np.nonzero(sel); l=lab[sel]; c=np.bincount(l,minlength=n)
    P=np.stack([np.bincount(l,v,minlength=n)/c for v in(yy,zz,xx)],1)
    P=np.vstack([P,[[1e6]*3]]); ok=np.ones(n+1,bool); ok[n]=False; w=np.array(w); hist=[]
    best=(1<<60,None)
    for r in range(rounds):
        e=push(P,lab,w,1.0*0.985**r+0.02,ok); hist.append(e)
        if e<best[0]: best=(e,P.copy())
        if verbose and r%40==0: print('   round',r,'wrong',e,'of',sel.sum(),flush=True)
        if e==0: break
    return lab,best[1],best[0],c,hist
if __name__=='__main__':
    rng=np.random.default_rng(3); S=(96,64,64); Q=rng.integers(-16,112,(900,3)).astype(float)
    Q=Q[(Q[:,1]<80)&(Q[:,2]<80)]
    from scipy.spatial import cKDTree
    pts=np.stack(np.meshgrid(*[np.arange(s) for s in S],indexing='ij'),-1).reshape(-1,3); code=cKDTree(Q).query(pts)[1].reshape(S).astype(np.int32)
    lab,P,e,c,h=fit(code); print(len(c),e)
    t=cKDTree(Q); big=[i for i in range(len(c)) if c[i]>300]; d,_=t.query(P[big]); print('distance to truth',np.percentile(d,[10,50,90]))
