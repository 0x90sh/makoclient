"""Table of a scan: for each dimension, runs of heights with the share of each block in full chunks."""
import sys,glob
from common import *
def runs(path,full=True):
    z=load(path); sel=z['chunks'][:,2]==1 if full else np.ones(len(z['chunks']),bool); b=z['blocks'][sel]; pal=[str(s).replace('minecraft:','') for s in z['palette']]; y0=int(z['min_y'])
    n=b.shape[0]*256; out=[]
    shares=np.stack([(b==i).sum(axis=(0,2,3)) for i in range(len(pal))],1)
    start=0
    for y in range(1,len(shares)+1):
        if y==len(shares) or (shares[y]!=shares[start]).any():
            out.append((y0+start,y0+y-1,{pal[i]:int(c) for i,c in enumerate(shares[start]) if c})); start=y
    return n,out
if __name__=='__main__':
    for p in sys.argv[2:]:
        for f in sorted(glob.glob(f'{sys.argv[1]}/{p}.npz')):
            n,o=runs(f); print(os.path.basename(f),n,len(o)); 
            if len(o)<=14:
                for a in o: print('   ',*a)
            else:
                for a in o[:5]+o[-5:]: print('   ',*a)
