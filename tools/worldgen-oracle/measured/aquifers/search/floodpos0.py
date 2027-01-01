from lev import *; from readpos import *
geo=None
for i in (0,1,2,7):
    v,(x0,y0,z0)=volume(f'../run2/a0/w1/c_flood_{i}.npz',1300,1700)
    if geo is None:
        C,B=centres(SEED,x0,x0+v.shape[2],y0,y0+v.shape[0],z0,z0+v.shape[1]); I,D=nearest4(C,np.array(B),x0,y0,z0,v.shape[2],v.shape[0],v.shape[1]); geo=1; F=C.reshape(-1,3); n=len(F)
    t,l,nw,nl,na=levels(v,I,D,n,y0); s=(nw+nl+na)>0; mixed=s&(nw>0)&(na>0); k=s&~mixed
    r=search(one(SEED,f'c{i}',-3),F[k,0],F[k,1],F[k,2],nw[k]>0); print(i,'centres',int(k.sum()),'mixed',int(mixed.sum()),'next best',r[1][0][0],r[1][1:]); print('   ',*[q for q in r if q[0][0]==r[0][0][0]][:4],sep='\n   ')
