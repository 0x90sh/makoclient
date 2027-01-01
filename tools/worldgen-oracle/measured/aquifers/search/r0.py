"""R0 and A0: differences between worlds and between water and marker. Chunks split by distance to the forced square."""
import sys
from common import *
D=sys.argv[1]
def g(w,d):
    z=load(f'{D}/{w}/{d}.npz'); return z['chunks'],np.array([str(s).replace('minecraft:','') for s in z['palette']])[z['blocks']] if z['blocks'].size<5e7 else (z['palette'],z['blocks'])
def diff(a,b,note):
    ca,A=a; cb,B=b
    if (ca[:,:2]!=cb[:,:2]).any(): print(note,'different chunks'); return
    d=A!=B; print(note,'differ',int(d.sum()),'of',d.size)
    for r in range(3):
        sel=np.array([max(0-x,x-3,0-z,z-3,0)==r for x,z,_ in ca]); print('   ring',r,'chunks',sel.sum(),'differ',int(d[sel].sum()))
    if d.any():
        u,c=np.unique(np.char.add(np.char.add(A[d],' > '),B[d]),return_counts=True); print('   ',sorted(zip(c.tolist(),u.tolist()),reverse=True)[:8])
if __name__=='__main__':
    for d in ('1','5'):
        w=g('w1',f'a0_water_{d}'); m=g('w1',f'a0_glass_{d}')
        u,c=np.unique(w[1],return_counts=True); print('density',d,'blocks',dict(zip(u.tolist(),c.tolist()))); u,c=np.unique(m[1],return_counts=True); print('   glass world',dict(zip(u.tolist(),c.tolist())))
        diff(w,g('w2',f'a0_water_{d}'),'R0 water, frozen twice'); diff(m,g('w2',f'a0_glass_{d}'),'R0 glass, frozen twice')
        diff(m,g('w3',f'a0_glass_{d}'),'glass, frozen and running'); diff(w,g('w3',f'a0_water_{d}'),'water, frozen and running')
        W=np.where(w[1]=='water[level=0]','glass',w[1]); diff((w[0],W),m,'frozen: water (sources as glass) against glass')
    for d in ('c_flood_0',):
        a=load(f'{D}/w1/{d}.npz')
        for w in ('w2','w3'):
            try: b=load(f'{D}/{w}/{d}.npz')
            except OSError: continue
            pa=a['palette'][a['blocks']] if False else a['blocks']; pb=b['blocks']; print(d,'w1',w,a['palette'],b['palette'],int((pa!=pb).sum()) if (a['palette']==b['palette']).all() else 'palette order')
