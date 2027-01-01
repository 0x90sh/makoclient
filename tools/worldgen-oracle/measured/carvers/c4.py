from core import *
B={'n2':2,'n3':3,'n4':4,'n5':5,'n6':6}
for s in(0,1):
    st=paths(s,.3,26,1000,8)
    for dim,n in B.items(): print('sections',s,dim,[(rc,diff(world(st,24,n,th=1.,hrf=4.,ys=2.,reach=rc),real(f'sections-s{s}',s,dim,24))) for rc in range(5)],flush=True)
