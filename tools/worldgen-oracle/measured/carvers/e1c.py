import csv,numpy as np
from t9 import starts
rows=[r for r in csv.DictReader(open(r'E:\mako\notes\wave1\sources-carvers\tables\c6-discs-counts.csv'))]
S={}
for s in(0,1):
    for cx,cz,x,z,r in starts(s,.08,14): S[(s,cx,cz)]=r
import copy
N=6000; V=[]
for r in rows:
    g=copy.copy(S[(int(r['seed']),int(r['cx']),int(r['cz']))]); V.append([g.next(31) for _ in range(N)])
V=np.array(V)
def val(v,n): return (v*n)>>31 if n&-n==n else v%n
for col,ws in(('ws0',1),('ws1',2),('ws2',3),('ws3',5),('base',1000)):
    miss=np.array([int(r[col])==0 for r in rows]); res=[]
    for n in range(2,17):
        q=val(V,n)
        for v in range(n):
            a=((q==v)==miss[:,None]).sum(0); k=np.argsort(-a,kind='stable')[:3]; res+=[(int(a[i]),int(i)+1,f'nextInt({n})={v}') for i in k]
    u=V/2**31
    for t in np.arange(.02,1,.02):
        a=((u<t)==miss[:,None]).sum(0); k=np.argsort(-a,kind='stable')[:2]; res+=[(int(a[i]),int(i)+1,f'fraction<{t:.2f}') for i in k]
        a=((u>=t)==miss[:,None]).sum(0); k=np.argsort(-a,kind='stable')[:2]; res+=[(int(a[i]),int(i)+1,f'fraction>={t:.2f}') for i in k]
    res.sort(key=lambda q:-q[0]); print('width_smoothness',ws,'missing',int(miss.sum()),'of',len(rows),'best',res[:6])
