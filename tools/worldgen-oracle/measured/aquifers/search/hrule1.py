"""Order of the polynomial along each axis: the spread of the k-th differences of h (mod 2^48) over blocks in a row."""
import csv
from common import *
H={}
for r in csv.DictReader(open('r1_h48.csv')):
    c=[int(v,16) for v in r['h48_candidates'].split()]; H[int(r['x']),int(r['y']),int(r['z'])]=c
print(len(H),'solved',sum(bool(c) for c in H.values()))
def s48(v): v&=M48; return v-(1<<48) if v>>47 else v
for ax in range(3):
    def g(n): p=[0,0,0]; p[ax]=n; c=H.get(tuple(p)); return c[len(c)//2] if c else None
    for name,rng in (('from -16',range(-16,0)),('from 0',range(0,32))):
        q=[g(n) for n in rng]
        if None in q: q=[v for v in q if v is not None][:17] if ax==1 else q
        if ax==1: q=[g(n) for n in (range(-8,0) if name=='from -16' else range(0,9))]
        d=q
        for o in range(1,5):
            d=[s48(b-a) for a,b in zip(d,d[1:])]
            m=min(d); sp=max(d)-m; print('xyz'[ax],name,'order',o,'first',d[:2],'spread',sp, 'bits',sp.bit_length())
