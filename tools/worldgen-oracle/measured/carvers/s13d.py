import sys; from core import *
tot=[0,0,0]; bad=[]
for s in(0,1):
    st=paths(s,.3,26,1000,8); k=dict(hrf=4.,ys=2.)
    for dim,n,e in [(f'n{i}',i,{}) for i in range(2,7)]+[(f'rot{i}',i,dict(rot=.5)) for i in range(1,5)]+[(f'th{i}',i,dict(th=4.,vcf=2.)) for i in range(2,5)]:
        d=diff(world(st,24,n,**k,**e),real(f'sections-s{s}',s,dim,24)); tot=[a+b for a,b in zip(tot,d)]
        if d[0] or d[1]: bad.append((s,dim,d[:2]))
print('TRIG',os.environ.get('TRIG'),'missing, too many, cut',tot,bad)
