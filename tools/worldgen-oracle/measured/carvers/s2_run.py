import sys,csv,json,collections
from s2 import *
def read(f):
    with open(f) as h: r=csv.reader(h); next(r); return [[float(x) for x in q[:2]]+[int(x) for x in q[2:]] for q in r]
ks=[k for k in range(-8,9) if k]
for name in sys.argv[1:]:
    rows=read(rf'E:\mako\notes\wave1\sources-carvers\tables\c3-{name}.csv'); fit=collections.Counter(); n=collections.Counter(); keep=[]
    for r in rows:
        res=solve(r,ks)
        for k,v in res.items(): fit[k]+=bool(v); n[k]+=len(v)
        keep.append([r[0],r[1],{k:v for k,v in res.items() if v}])
    print(name,len(rows),'marks; explained:',dict(fit),'; states in all:',dict(n))
    json.dump(keep,open(f'states-{name}.json','w'))
