from core import *
for s in(0,1):
    st=paths(s,.01,40,1,260); B=real(f'fields-s{s}',s,'df2',16)
    print(s,'starts within a square of',[(f,diff(world(st,16,224,th=2.,far=f),B)[:2]) for f in(5,6,7,8,9,10,11,12)],flush=True); print(s,'within a circle of',[(f,diff(world(st,16,224,th=2.,far=-f),B)[:2]) for f in(7,8,9,10,11,12)],flush=True)
