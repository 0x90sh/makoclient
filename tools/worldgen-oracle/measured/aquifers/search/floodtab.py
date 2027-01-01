import sys
from lev import *
geo=None; rows={}
for i in range(26):
    f=f'../run2/flood/w1/flood_2000_{i}.npz'
    v,(x0,y0,z0)=volume(f,-54,130)
    if geo is None:
        C,B=centres(SEED,x0,x0+v.shape[2],y0,y0+v.shape[0],z0,z0+v.shape[1]); I,D=nearest4(C,np.array(B),x0,y0,z0,v.shape[2],v.shape[0],v.shape[1]); geo=1; F=C.reshape(-1,3); n=len(F)
    t,l,nw,nl,na=levels(v,I,D,n,y0); s=(nw+nl+na)>40; val=round(-1.25+.1*i,2)
    for k in np.nonzero(s)[0]:
        st='E' if nw[k]==0 else ('S' if na[k]==0 or l[k]==63 else ('L%d'%l[k] if l[k]==t[k]+1 else '?'))
        rows.setdefault(int(F[k,1]),{}).setdefault(val,{}); q=rows[int(F[k,1])][val]; q[st]=q.get(st,0)+1
vals=[round(-1.25+.1*i,2) for i in range(26)]
print('cy',*vals)
for cy in sorted(rows): print(cy,*['/'.join(sorted(rows[cy].get(v,{}))) or '-' for v in vals])
