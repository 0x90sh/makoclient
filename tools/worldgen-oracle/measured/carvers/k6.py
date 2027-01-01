import sys,collections,pickle; import numpy as np; from rule import chunk_random; from k1 import *; from core import real; from scipy.ndimage import distance_transform_edt
NS=(512,1000,997,991,983,977)
def go(s,R_=16,N=700,rad=3):
    W=[real(f'cave_states-s{s}',s,f'm{n}',R_,low=-512,H=1024) for n in NS]; out={}; share=[]
    for cx in range(-R_,R_):
        for cz in range(-R_,R_):
            r=chunk_random(s,0,cx,cz)
            if r.next(24)/2**24>=.05: continue
            v=[r.next(31) for _ in range(N)]; hit=[]   # v[i] is draw i + 2
            for i in range(1,N-1):
                x=cx*16+(v[i-1]>>27)+R_*16; z=cz*16+(v[i+1]>>27)+R_*16
                if all(w[max(x-rad,0):x+rad+1,max(z-rad,0):z+rad+1,(y:=(v[i]>>22 if n==512 else v[i]%n)-500+512)-rad:y+rad+1].any() for w,n in zip(W,NS)): hit.append(i+2)
            out[(cx,cz)]=(hit,v)
    return out
if __name__=='__main__':
    for s in [int(a) for a in sys.argv[1:]]:
        o=go(s); pickle.dump(o,open(f'k6-{s}.pkl','wb')); print('seed',s,'start chunks',len(o))
        for c,(h,v) in sorted(o.items()): print(c,h)
        print('gaps',sorted(collections.Counter(b-a for h,_ in o.values() for a,b in zip(h,h[1:])).items()))
