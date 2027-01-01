"""Cave shapes: the pieces that hang together in a world, with box, size and outline."""
import numpy as np,hashlib,os,pickle
from lib import comps,R
def pieces(job,s,dim):
    f=f'pieces-{job}-{s}-{dim}.pkl'
    if os.path.exists(f): return pickle.load(open(f,'rb'))
    p=np.load(os.path.join(R,job,str(s),dim+'.npz'))['pos']; k,l=comps(p,3); o=np.argsort(l,kind='stable'); out=[]
    for q in np.split(p[o],np.cumsum(np.bincount(l,minlength=k))[:-1]) if k else []:
        q=q[np.lexsort((q[:,1],q[:,2],q[:,0]))]; lo,hi=q.min(0),q.max(0); rel=q-np.array([0,lo[1],0])
        out.append(dict(n=len(q),lo=lo,hi=hi,key=hashlib.sha1(rel.astype(np.int32).tobytes()).hexdigest()[:16],q=q))
    pickle.dump(out,open(f,'wb')); return out
