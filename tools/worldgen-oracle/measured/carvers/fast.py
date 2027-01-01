"""Starts with all their draws (kept on disk), and quick boxes out of a world."""
import os,pickle,numpy as np
from t9 import starts
from t13 import sections
def paths(s,p,R_,ws,n,H=384):
    f=f'cache-{s}-{p}-{R_}-{ws}-{n}-{H}.pkl'
    if os.path.exists(f): return pickle.load(open(f,'rb'))
    st=starts(s,p,R_); out=[(a[0],a[1],a[2],a[3])+sections(a[4],ws,n,H) for a in st]; pickle.dump(out,open(f,'wb')); return out
class World:
    def __init__(w,job,s,dim):
        from lib import R
        w.P=np.load(os.path.join(R,job,str(s),dim+'.npz'))['pos']; w.x=w.P[:,0]
    def box(w,x,z,h,y0=-9999,y1=9999):
        i,j=np.searchsorted(w.x,[x-h,x+h+1]); q=w.P[i:j]; return q[(q[:,2]>=z-h)&(q[:,2]<=z+h)&(q[:,1]>=y0)&(q[:,1]<=y1)]
