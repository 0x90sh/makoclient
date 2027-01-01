import csv,json,numpy as np
from lcg import *
# C2: exact comparison of the whole tables
T={}
for s in(0,1):
    for r in csv.reader(open(rf'E:\mako\notes\wave1\sources-carvers\tables\c2-places-seed{s}.csv')):
        if r[0]!='list': T.setdefault((s,r[0]),[]).append(tuple(r[1:]))
K=list(T); print('equal place tables:',[(a,b) for i,a in enumerate(K) for b in K[i+1:] if T[a]==T[b]])
# S3
def forms(k,S):
    a,c=jump(k); t=np.array([(s*a+c)&M for s in S],dtype=np.uint64)
    v=(t>>np.uint64(17)).astype(np.int64)
    a,c=jump(1); t2=np.array([(int(s)*a+c)&M for s in t],dtype=np.uint64)
    yield 'float',(t>>np.uint64(24)).astype(float)/(1<<24)
    yield 'double',((t>>np.uint64(22)).astype(float)*2**27+(t2>>np.uint64(21)).astype(float))/2**53
    for n in range(1,33): yield f'int {n}',((n*v)>>31 if n&-n==n else v%n).astype(float)
for name in('states-seed2','states-seed-1'):
    rows=[r for r in json.load(open('states-'+name+'.json')) if len(r[2].get('1',[]))==1 and len(r[2])==1]
    S=[r[2]['1'][0] for r in rows]; x=np.array([r[0] for r in rows]); z=np.array([r[1] for r in rows])
    print(name,len(rows))
    for ax,w in(('x',x),('z',z)):
        res=[]
        for k in range(-16,9):
            for f,u in forms(k,S):
                if f in('float','double'): u=u*16
                # distance to the nearest chunk corner + u + offset: spread around the circle of 16
                ph=(w-u)/16*2*np.pi; R=abs(np.exp(1j*ph).mean()); off=np.angle(np.exp(1j*ph).mean())*16/2/np.pi
                d=(w-u-off+8)%16-8; res.append((round(float(np.abs(d).max()),2),round(float(d.std()),2),k,f,round(float(off),2)))
        res.sort(); print(ax,res[:6])
