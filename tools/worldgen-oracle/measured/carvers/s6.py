import csv,itertools,copy
from e1d import path
from rule import *; from t9 import starts
rows=list(csv.DictReader(open(r'E:\mako\notes\wave1\sources-carvers\tables\c6-discs-counts.csv'))); S={}
for s in(0,1):
    for cx,cz,x,z,r in starts(s,.08,14): S[(s,cx,cz)]=r
G=[]
for r in rows:
    u,g=path(copy.copy(S[(int(r['seed']),int(r['cx']),int(r['cz']))])); G.append([g.next(31) for _ in range(1700)])
cols=(('ws0',1),('ws1',2),('ws2',3),('ws3',5),('base',1000)); res={}
def i31(v,n): return (v*n)>>31 if n&-n==n else v%n
for o,H,test,first,a,b in itertools.product(range(7),(383,384,385),('0','last','float'),('test','always','always, no draw'),(0,1,2),(1,2,3)):
    ends=[]
    for col,w in cols:
        for r,v in zip(rows,G):
            k=o
            for h in range(H):
                if h==0 and first=='always, no draw': k+=b; continue
                if h==0 and first=='always': t=True
                elif test=='0': t=i31(v[k],w)==0
                elif test=='last': t=i31(v[k],w)==w-1
                else: t=(v[k]>>7)/(1<<24)<1/w
                k+=1+(b if t else a)
                if k>1600: break
            ends.append((w,k,int(r[col])==0,v))
    for more in range(9):
        by={w:0 for _,w in cols}
        for w,k,m,v in ends:
            if k+more<1700: by[w]+=(v[k+more]>>29==0)==m
        res[(o,H,test,first,a,b,more)]=by
best=sorted(res.items(),key=lambda q:-sum(q[1].values()))
print(len(res),'rules, starts',len(rows)); [print(sum(b.values()),'of',5*len(rows),k,b) for k,b in best[:14]]
