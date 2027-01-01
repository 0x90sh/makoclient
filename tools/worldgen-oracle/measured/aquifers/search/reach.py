"""Blocks whose nearest centre is not the one that the sixteen colourings show: where is the nearest one, in boxes?"""
from lev import *
code=None
for i in range(16):
    v,(x0,y0,z0)=volume(f'../run2/a0/w1/c_flood_{i}.npz',1290,1990); assert (v<2).all(); code=(v.astype(np.int32)<<i) if code is None else code|(v.astype(np.int32)<<i)
C,B=centres(SEED,x0,x0+code.shape[2],y0,y0+code.shape[0],z0,z0+code.shape[1]); I,D=nearest4(C,np.array(B),x0,y0,z0,code.shape[2],code.shape[0],code.shape[1]); F=C.reshape(-1,3); n=len(F)
one=D[...,0]<D[...,1]; o=I[...,0][one]; k=code[one]
# code of a centre: the code of most of its blocks
order=np.lexsort((k,o)); oo,kk=o[order],k[order]; best={}
ch=np.nonzero(np.diff(oo)|np.diff(kk))[0]+1; st=np.r_[0,ch]; ln=np.diff(np.r_[st,len(oo)])
for s,l in zip(st,ln):
    c=int(oo[s]); 
    if l>best.get(c,(0,0))[0]: best[c]=(int(l),int(kk[s]))
cc=np.full(n,-1); 
for c,(l,q) in best.items(): cc[c]=q
bad=one&(code!=cc[I[...,0]]); print('blocks',code.size,'one nearest',int(one.sum()),'other colour',int(bad.sum()))
gy,gz=C.shape[1],C.shape[2]; out={}; who={}
for y,z,x in np.argwhere(bad):
    i=I[y,z,x]; X,Y,Z=x0+x,y0+y,z0+z
    f=[(int(j)//(gy*gz)+B[0]-X//16,int(j)//gz%gy+B[1]-Y//12,int(j)%gz+B[2]-Z//16) for j in i]; a=(f[0],int(X%16),int(Y%12),int(Z%16)); out.setdefault(f[0],[]).append(a[1:])
    who.setdefault(f[0],[]).append([q for q in range(1,4) if cc[i[q]]==code[y,z,x]][:1])
for f,v in sorted(out.items(),key=lambda t:-len(t[1])): v=np.array(v); print('nearest box offset',f,'blocks',len(v),'x',sorted(set(v[:,0].tolist())),'y',sorted(set(v[:,1].tolist())),'z',sorted(set(v[:,2].tolist())),'shown by',who[f][:5])
# used offsets among right blocks
good=one&~bad; J=I[...,0]; ys,zs,xs=np.nonzero(good); j=J[good]; off=np.stack([j//(gy*gz)+B[0]-(xs+x0)//16,j//gz%gy+B[1]-(ys+y0)//12,j%gz+B[2]-(zs+z0)//16],1); u,c=np.unique(off,axis=0,return_counts=True); print('offsets used by right blocks',[(tuple(a),b) for a,b in zip(u.tolist(),c.tolist())])
np.savez('reach.npz',code=code.astype(np.uint16)); 
print('--- without centres that have two colours of their own')
# a centre with a level of its own inside one colouring: a good share of its blocks has another code
tot=np.bincount(o,minlength=n); b2=np.bincount(I[...,0][bad],minlength=n); pure=b2<=0.02*np.maximum(tot,1)
pure&=tot>200
bb=bad&pure[I[...,0]]; print('blocks left',int(bb.sum())); rows=[]
for y,z,x in np.argwhere(bb):
    i=I[y,z,x]; X,Y,Z=x0+x,y0+y,z0+z; q=[q for q in range(1,4) if cc[i[q]]==code[y,z,x]]; f=lambda j:(int(j)//(gy*gz)+B[0]-X//16,int(j)//gz%gy+B[1]-Y//12,int(j)%gz+B[2]-Z//16)
    rows.append(tuple(map(int,(X%16,Y%12,Z%16,*f(i[0]),*(f(i[q[0]]) if q else (9,9,9)),D[y,z,x,0],D[y,z,x,q[0]] if q else -1))))
for r in sorted(rows): print('  in box',r[:3],'nearest',r[3:6],'d2',r[9],'shown',r[6:9],'d2',r[10])
ok=good&pure[J]; ys,zs,xs=np.nonzero(ok); j=J[ok]; X,Y,Z=xs+x0,ys+y0,zs+z0
for nm,p,dd,m in (('x',X%16,j//(gy*gz)+B[0]-X//16,16),('y',Y%12,j//gz%gy+B[1]-Y//12,12),('z',Z%16,j%gz+B[2]-Z//16,16)):
    print(nm,'offset -> places in the box where such a centre is used',{d:(sorted(set(p[dd==d].tolist()))[:1]+sorted(set(p[dd==d].tolist()))[-1:]) for d in range(-2,3) if (dd==d).any()})
