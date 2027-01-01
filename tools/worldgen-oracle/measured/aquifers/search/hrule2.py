"""Square coefficient of each axis from h(B+d)-h(B)-h(d) = 2 a B d, for larger and larger B; then how many low bits are cut."""
import csv
from fractions import Fraction as Fr
from common import *
H={}
for r in csv.DictReader(open('r1_h48.csv')):
    c=[int(v,16) for v in r['h48_candidates'].split()]; H[int(r['x']),int(r['y']),int(r['z'])]=(c[0]+c[-1])//2
def s48(v,m=1<<48): v%=m; return v-m if v>=m//2 else v
for ax in range(3):
    g=lambda n: H.get(tuple(n if i==ax else 0 for i in range(3)))
    est=Fr(s48(g(2)-2*g(1)+g(0))) if g(2) is not None else None
    print('xyz'[ax],'2a start',float(est))
    big=[(16<<k) for k in range(3,21,2)] if ax!=1 else [20,40,80,160]
    for B in big:
        for d in ((5,13) if ax!=1 else (20,26)):
            if None in (g(B+d),g(B),g(d)): continue
            v=(g(B+d)-g(B)-g(d))%(1<<48); m=B*d
            n=round((est*m-v)/(1<<48)); new=Fr(v+n*(1<<48),m)
            print(f'  B={B} d={d} miss in units of 2^48 {float((est*m-v)/(1<<48)-n):+.9f}  2a={float(new):.9f} +- {64/m:.1e}'); est=new
    for s in range(0,33):
        c=est/2*(1<<s); k=round(c); 
        tol=Fr(64*(1<<s),big[-1]*(13 if ax!=1 else 26))
        if tol<Fr(1,4) and abs(c-k)<=tol: print('  cut',s,'-> whole number',k,'off by',float(c-k),'tolerance',float(tol))
