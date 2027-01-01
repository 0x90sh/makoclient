import csv,itertools,copy; from rule import *
def rows(kind,i):
    o=[]
    for s in(0,1):
        R=[r for r in csv.DictReader(open(rf'E:\mako\notes\wave1\sources-carvers\tables\c4-providers-seed{s}.csv')) if r['provider']==f'{kind}{i}' and 4<=int(r['high'])-int(r['low'])+1<=5 and -61<int(r['low']) and int(r['high'])<311]
        for cx in range(-8,8):
            for cz in range(-8,8):
                r=chunk_random(s,0,cx,cz); r.next(1); x=cx*16+r.int(16); zs=[]
                g=copy.copy(r)
                for k in range(4): g.next(1); h=copy.copy(g); zs.append(cz*16+h.int(16))
                n=[m for m in R if abs(float(m['mean_x'])-x)<2.6 and cz*16-3<float(m['mean_z'])<cz*16+19]
                if len(n)==1: o.append((r,(int(n[0]['low'])+int(n[0]['high']))/2+64,float(n[0]['mean_z']),zs))
    return o
def test(name,D,f,keys):
    r=[]
    for c in keys:
        bad=0
        for P,v in D:
            for g,y,z,zs in P:
                try: bad+=abs(f(copy.copy(g),v,c)-y)>1.01
                except ValueError: bad+=1
            if bad>40: break
        r.append((bad,c))
    r.sort(key=lambda q:q[0]); print(name,'marks',sum(len(P) for P,_ in D),'best (wrong, constants)',r[:5],flush=True)
def I(g,n):
    if n<=0: raise ValueError
    return g.int(n)
N=384
K={'trapezoid':1,'biased_to_bottom':1,'very_biased_to_bottom':2}
for kind,vals in(('trapezoid',(0,50,101)),('biased_to_bottom',(1,10,100)),('very_biased_to_bottom',(1,10,100))):
    D=[]
    for i,v in enumerate(vals):
        P=rows(kind,i); Q=[p for p in P if abs(p[2]-p[3][K[kind]])<2.6]; D.append((Q,v)); print(kind,v,'marks',len(P),'with the right z',len(Q))
    R2=range(-2,3)
    if kind=='trapezoid':
        for P,q in D:
            r=[]
            for m1 in range(1,N+2):
                for m2 in ((N-m1)+e for e in range(-2,4)):
                    if m2<1: continue
                    bad=0
                    for g,y,z,zs in P:
                        h=copy.copy(g); bad+=abs(h.int(m1)+h.int(m2)-y)>1.01
                        if bad>14: break
                    if bad<=14: r.append((bad,m1,m2))
            print('  plateau',q,'sum of nextInt(m1) + nextInt(m2), every m1, m2 near N - m1: (wrong, m1, m2)',sorted(r)[:6],flush=True)
    elif kind=='biased_to_bottom': test('  two nested',D,lambda g,b,c:I(g,I(g,N-b+c[0])+b+c[1]),list(itertools.product(R2,R2)))
    else: test('  three nested',D,lambda g,b,c:I(g,I(g,I(g,N-b+c[0])+b+c[1])+b+c[2]),list(itertools.product(range(-1,3),repeat=3)))
