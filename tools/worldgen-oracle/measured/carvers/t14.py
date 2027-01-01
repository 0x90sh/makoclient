from t13 import *; import collections
T=collections.defaultdict(collections.Counter)
for s in(0,1):
    st=starts(s,.1,11); L=[load(f'growth-s{s}',s,f'df{i:02}')[0] for i in range(1,25)]
    for i,(cx,cz,x,z,r) in enumerate(st):
        if max(abs(x),abs(z))>122: continue
        far=min(max(abs(x-a[2]),abs(z-a[3])) for j,a in enumerate(st) if j!=i)
        u,t,d=sections(r,1000,30); k=next(j+1 for j in range(30) if int(d[j][7]*4))
        for f,P in enumerate(L,1):
            if far<f*1.2+10: break     # a neighbour could be seen
            if len(P) and ((abs(P[:,0]-x)<5+k)&(abs(P[:,2]-z)<5+k)).any(): T[k][f]+=1; break
with open(out+r'\c5-first-seen.csv','w',newline='\n') as f:
    f.write('first section not left out,distance_factor percent at which the path is first seen,paths\n')
    for k in sorted(T):
        for i,c in sorted(T[k].items()): f.write(f'{k},{i},{c}\n'); print('first section',k,'seen from factor',i/100,'paths',c)
