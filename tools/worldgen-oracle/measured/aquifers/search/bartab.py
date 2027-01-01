"""bartab.py RUNDIR PREFIX OUT: for each scene, blocks that are stone in at least one world, with their strength and their four nearest centres."""
import sys,glob
sys.path.insert(0,'E:/mako/fresh/aquifers/tools/worldgen-oracle/aquifers')
from model import *
@nb.njit(parallel=True,cache=True)
def near4(C,B,x0,y0,z0,nx,ny,nz):
    """Four nearest centres; at equal distance the later one (x, then y, then z upward) first, as A10 found for the nearest."""
    I=np.empty((ny,nz,nx,4),np.int32); D=np.empty((ny,nz,nx,4),np.int32); gx,gy,gz=C.shape[:3]
    for yi in nb.prange(ny):
        for zi in range(nz):
            for xi in range(nx):
                x,y,z=x0+xi,y0+yi,z0+zi; X,Y,Z=(x-5)//16-B[0],(y+1)//12-B[1],(z-5)//16-B[2]; i4=np.full(4,-1); d4=np.full(4,1<<30)
                for a in range(X,X+2):
                    for b in range(Y-1,Y+2):
                        for c in range(Z,Z+2):
                            d=(C[a,b,c,0]-x)**2+(C[a,b,c,1]-y)**2+(C[a,b,c,2]-z)**2
                            for q in range(4):
                                if d<=d4[q]:
                                    for r in range(3,q,-1): d4[r]=d4[r-1]; i4[r]=i4[r-1]
                                    d4[q]=d; i4[q]=(a*gy+b)*gz+c; break
                for q in range(4): I[yi,zi,xi,q]=i4[q]; D[yi,zi,xi,q]=d4[q]
    return I,D
def N(stem,k,c,f,o): return n(SEED,f'{stem}_{k}',c,f,o)
def scene(nm):
    z=const(0); e=dict(flood=const(.6),spread=z,lava=z,erosion=z,depth=z,surface=const(2000)); sea=2031
    if nm=='se': e['flood']=N(nm,'floodedness',0,1000.,-3); sea=100
    if nm=='sehigh': e['flood']=N(nm,'floodedness',0,1000.,-3); sea=300
    if nm=='ls': e['flood']=N(nm,'floodedness',.8,1000.,-3); sea=100
    if nm in('ll','lava'): e['spread']=N(nm,'spread',0,3.,-1)
    if nm=='lava': e['lava']=N(nm,'lava',0,1.,-1); sea=-1000
    return sea,e
def geometry(path,sc,seed=SEED):
    v,(x0,y0,z0)=volume(path); ny,nz,nx=v.shape; C,B=centres(seed,x0,x0+nx,y0,y0+ny,z0,z0+nz); F=C.reshape(-1,3); sea,e=sc; lev,kind=status(F,sea,**e); I,D=near4(C,np.array(B),x0,y0,z0,nx,ny,nz); return v,(x0,y0,z0),F,lev,kind,I,D,sea
if __name__=='__main__':
    run,pre,out=sys.argv[1:4]; import probes; dens=getattr(probes,sys.argv[4]); T={}
    for nm in ('se','sehigh','ll','ll0','ls','lava'):
        cnt=None; last=None; bad=0; wrong=0
        for i in range(len(dens)):
            p=f'{run}/{pre}{i}_{nm}.npz'
            if cnt is None:
                v,(x0,y0,z0),F,lev,kind,I,D,sea=geometry(p,scene(nm)); cnt=np.zeros(v.shape,np.int16); last=np.ones(v.shape,bool); y=(np.arange(v.shape[0])+y0)[:,None,None]; o=I[...,0]; want=np.where(y<min(-54,sea),2,np.where(y<lev[o],kind[o],0))
            else: v=volume(p)[0]
            s=v==3; bad+=int((s&~last).sum()); wrong+=int((~s&(v!=want)).sum()); cnt+=s; last=s
        q=np.argwhere(cnt>0); a=q[:,0],q[:,1],q[:,2]; i4=I[a]
        T[nm]=np.concatenate([q[:,[2]]+x0,q[:,[0]]+y0,q[:,[1]]+z0,cnt[a][:,None],D[a],lev[i4],kind[i4]],1).astype(np.int32)
        # every block that is never stone, a sample of 400,000, count 0
        r=np.random.default_rng(0); z=np.argwhere(cnt==0); z=z[r.permutation(len(z))[:400000]]; a=z[:,0],z[:,1],z[:,2]; i4=I[a]
        T[nm+'_never']=np.concatenate([z[:,[2]]+x0,z[:,[0]]+y0,z[:,[1]]+z0,cnt[a][:,None],D[a],lev[i4],kind[i4]],1).astype(np.int32)
        print(nm,'blocks',cnt.size,'ever stone',len(q),'at the lowest density',int((cnt==len(dens)).sum()),'| stone that came back at a lower density',bad,'| not stone and not what A4 says',wrong,flush=True)
    np.savez_compressed(out,**T)
