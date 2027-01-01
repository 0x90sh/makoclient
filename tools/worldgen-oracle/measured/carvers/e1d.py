import csv,collections
from rule import *; from lib import *
from t9 import starts
def path(r):
    """after the start draws: direction, then the path's own generator"""
    u=r.float(); return u,Random(r.long())
# one section, width_smoothness 1, world of 384
rows=list(csv.DictReader(open(r'E:\mako\notes\wave1\sources-carvers\tables\c6-discs-counts.csv'))); S={}
for s in(0,1):
    for cx,cz,x,z,r in starts(s,.08,14): S[(s,cx,cz)]=r
t=collections.Counter()
for r in rows:
    u,g=path(S[(int(r['seed']),int(r['cx']),int(r['cz']))]); v=[g.next(31) for _ in range(1200)]
    t[(r['ws0']=='0',(v[384*3+6]>>29)==0)]+=1
print('one section: (missing, draw 1159 is 0 of 4)',dict(t))
# two sections, tiny10-12 and heights, seeds 0 and 1: chunks that stand alone
t=collections.Counter()
for s in(0,1):
    st=starts(s,1.1)
    for cx,cz,x,z,r in st:
        if max(abs(x),abs(z))>121 or sum(max(abs(x-a[2]),abs(z-a[3]))<11 for a in st)>1: continue
        p=load('first-1',s,'tiny11')[0]; n=int(((abs(p[:,0]-x)<6)&(abs(p[:,2]-z)<6)).sum())
        u,g=path(r); v=[g.next(31)>>29 for _ in range(1200)]
        t[(n>0,sum(v[1158+8*i]!=0 for i in range(2)))]+=1
print('two sections: (marked, sections expected)',dict(t))
