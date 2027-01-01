import csv,itertools,numpy as np
ns=(256,367,373,379,383,384)
def crt(res,mods):
    x,m=0,1
    for r,n in zip(res,mods): x+=m*(((r-x)*pow(m,-1,n))%n); m*=n
    return x%m,m
for s in(0,1):
    R=list(csv.DictReader(open(rf'E:\mako\notes\wave1\sources-carvers\tables\c3-heights-seed{s}.csv')))
    # (a)
    fa=0
    for r in R:
        iv=[((int(r[f'low_{n}'])+64)/n,(int(r[f'high_{n}'])+65)/n) for n in ns]
        fa+=max(i[0] for i in iv)<min(i[1] for i in iv)
    print('seed',s,'marks',len(R),'(a) fits',fa)
    for name,top in(('(b)',False),('(c)',True)):
      for bits in(31,32,24):
        fit={c:0 for c in range(-3,4)}; cnt=[]
        for r in R:
            mid={n:(int(r[f'low_{n}'])+int(r[f'high_{n}']))//2+64 for n in ns}; slack={n:(int(r[f'low_{n}'])+int(r[f'high_{n}']))%2 for n in ns}
            sol=set()
            for c in range(-3,4):
                # the middle as seen, minus c, in the four odd ranges; then the other two are checked with +-1
                for d in itertools.product((-1,0,1),repeat=4):
                    v,m=crt([(mid[n]-c+e)%n for n,e in zip(ns[1:5],d)],ns[1:5])
                    if v>=1<<bits: continue
                    a=(v>>(bits-8)) if top else v%256
                    if abs(a-(mid[256]-c))<=1 and abs(v%384-(mid[384]-c))<=1: sol.add((c,v,d)); 
            for c in {q[0] for q in sol}: fit[c]+=1
            cnt.append(len(sol))
        print(name,bits,'bits: marks explained with c =',fit)
