"""bar2tab.py RUNDIR OUT: for each scene and each block with D2 - D1 <= 30 or D3 - D1 <= 60: largest |density| that was stone, smallest that was not."""
import sys
from bartab import *
import probes
run,out=sys.argv[1:3]; T={}; NZ=[one(SEED,f'dens{k}',-1) for k in range(5)]
for nm in ('se','sehigh','ll','ll0','ls','lava'):
    v,(x0,y0,z0),F,lev,kind,I,D,sea=geometry(f'{run}/n0_{nm}.npz',scene(nm)); L=lev[I]; K=kind[I]; eq=(L[...,0]==L[...,1])&(K[...,0]==K[...,1])&(L[...,0]==L[...,2])&(K[...,0]==K[...,2])
    q=((D[...,1]-D[...,0]<=30)|(D[...,2]-D[...,0]<=60))&~eq; a=np.nonzero(q); X,Y,Z=a[2]+x0,a[0]+y0,a[1]+z0; dens=[np.abs(many(*nz,X.astype(float),Y.astype(float),Z.astype(float))) for nz in NZ]
    lo=np.zeros(len(X)); hi=np.full(len(X),np.inf); odd=0
    for i,(s,k) in enumerate(probes.BAR2):
        st=volume(f'{run}/n{i}_{nm}.npz')[0]==3; odd+=int((st&~q).sum()); b=st[a]; d=s*dens[k]; lo=np.where(b,np.maximum(lo,d),lo); hi=np.where(~b,np.minimum(hi,d),hi)
    print(nm,'blocks',len(X),'stone elsewhere',odd,'contradictions in one block',int((lo>=hi).sum()),'ever stone',int((lo>0).sum()),'median hi/lo',float(np.median((hi/np.maximum(lo,1e-12))[lo>0])),flush=True)
    i4=I[a]; T[nm]=np.concatenate([np.stack([X,Y,Z],1),D[a],lev[i4],kind[i4]],1).astype(np.int16); T[nm+'_lo']=lo; T[nm+'_hi']=hi
np.savez_compressed(out,**T)
