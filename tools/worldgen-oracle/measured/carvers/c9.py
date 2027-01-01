from core import *
for s in(0,1):
    st=paths(s,.3,26,1000,8); b=lambda d:real(f'sections-s{s}',s,d,24); k=dict(hrf=4.,ys=2.)
    for n in(4,5,6): print(s,f'n{n}',diff(world(st,24,n,**k),b(f'n{n}')),end=' ',flush=True)
    for n in(1,2,3,4): print(s,f'rot{n}',diff(world(st,24,n,rot=.5,**k),b(f'rot{n}')),end=' ',flush=True)
    print()
    for n in(3,4):
        B=b(f'th{n}'); print(s,f'th{n}, centre factor as sine, tent, parabola, sine^2, root, 1-root:',[diff(world(st,24,n,th=4.,vcf=2.,centre=c,**k),B)[:2] for c in range(6)],flush=True)
