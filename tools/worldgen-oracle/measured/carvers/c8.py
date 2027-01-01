from core import *; import collections
R_=24; tab=collections.defaultdict(lambda:[0,0,0]); ex=[]
for s in(0,1):
    st=paths(s,.3,26,1000,8); A=world(st,24,3,th=1.,hrf=4.,ys=2.,reach=3); B=real(f'sections-s{s}',s,'n3',24); D=(A!=B)
    xy=np.array([(a[2],a[3]) for a in st]); E=np.abs(xy[:,None]-xy[None]).max(2); np.fill_diagonal(E,999)
    for i,a in enumerate(st):
        if max(abs(a[2]),abs(a[3]))>360 or E[i].min()<24: continue
        x,z=a[2]+384,a[3]+384; e=int(D[x-13:x+14,z-13:z+14].sum()); v=tuple(int(q[7]>=.25) for q in a[6][:3]); t=tab[v]; t[0]+=1; t[1]+=e>0; t[2]+=e
        if e: ex.append((e,s,a,v))
for k,v in sorted(tab.items()): print('visible',k,'starts, with errors, blocks',v)
for e,s,a,v in sorted(ex,key=lambda q:-q[0])[:12]:
    d=np.array(a[6]); print(e,s,a[:2],v,'turn %.4f'%(.2*(d[0][4]-d[0][5])*d[0][6]),'draws1',np.round(d[0],2),'u %.3f'%a[4])
