"""states.py DIR OUT: one table per dimension: centre, highest fluid, lowest air, counts of water, lava, air."""
import sys,glob,re
from lev2 import *
geo={}
def table(path,seed=SEED,lo=None,hi=None):
    v,(x0,y0,z0)=volume(path,lo,hi); k=(seed,v.shape,x0,y0,z0)
    if k not in geo:
        geo.clear(); C,B=centres(seed,x0,x0+v.shape[2],y0,y0+v.shape[0],z0,z0+v.shape[1]); geo[k]=(C.reshape(-1,3),*nearest4(C,np.array(B),x0,y0,z0,v.shape[2],v.shape[0],v.shape[1]))
    F,I,D=geo[k]; t,l,nw,nl,na=levels(v,I,D,len(F),y0); s=(nw+nl+na)>0
    return np.stack([F[s,0],F[s,1],F[s,2],t[s],l[s],nw[s],nl[s],na[s]],1)
if __name__=='__main__':
    for f in sorted(glob.glob(sys.argv[1])): np.save(f'st/{os.path.basename(f)[:-4]}.npy',table(f))
