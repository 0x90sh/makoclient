from ywnn import *
hits={}
for bx in range(0,24):
  for bz in range(0,8):
    x0,z0=bx*128,bz*128
    C,B=centres(SEED,x0,x0+128,-64,384,z0,z0+128); lev2._c.clear(); a=nn(C,np.array(B),x0,-64,z0,128,448,128,1); b=nn(C,np.array(B),x0,-64,z0,128,448,128,2)
    ys=np.arange(448); m=((ys-64)%12==10)[:,None,None]&(a!=b)
    for y,z,x in np.argwhere(m): hits.setdefault(((x0+int(x))>>4,(z0+int(z))>>4),[]).append((x0+int(x),int(y)-64,z0+int(z)))
print(sum(map(len,hits.values())),'blocks in',len(hits),'chunks'); print(sorted(hits.items(),key=lambda t:-len(t[1]))[:12])
