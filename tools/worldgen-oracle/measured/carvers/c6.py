from core import *
for s in(0,1):
    st=paths(s,.3,26,1000,8)
    for dim,n in(('n2',2),('n3',3)):
        B=real(f'sections-s{s}',s,dim,24); print('sections',s,dim,[((m,rc),diff(world(st,24,n,th=1.,hrf=4.,ys=2.,reach=rc,mode=m),B)[:2]) for m in(0,1) for rc in(1,2,3,4)],flush=True)
