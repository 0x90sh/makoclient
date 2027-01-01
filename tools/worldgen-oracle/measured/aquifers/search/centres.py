import sys,pickle
from common import *; import cells
D=sys.argv[1]; lo,hi=int(sys.argv[2]),int(sys.argv[3]); code=None
for i in range(16):
    z=load(f'{D}/c_flood_{i}.npz'); pal=[str(s).split(':')[1] for s in z['palette']]; ch=z['chunks']; y0=int(z['min_y'])
    b=z['blocks'][:,lo-y0:hi-y0]; assert pal.index('stone')not in np.unique(b) if 'stone' in pal else True
    bit=(b==pal.index('glass')).astype(np.int32)<<i; code=bit if code is None else code|bit
cx0,cz0=ch[:,0].min(),ch[:,1].min(); nx,nz=np.ptp(ch[:,0])+1,np.ptp(ch[:,1])+1
vol=np.zeros((hi-lo,nz*16,nx*16),np.int32)
for n,c in enumerate(ch):
    a,e=(c[1]-cz0)*16,(c[0]-cx0)*16; vol[:,a:a+16,e:e+16]=code[n]
print('box',vol.shape,'different codes',len(np.unique(vol)))
lab,sizes=cells.components(vol); print('regions',len(sizes),'sizes',np.percentile(sizes,[1,5,25,50,75,95,99]),'small',(sizes<20).sum())
best=None
for w in ((1,1,1),):
    lab,P,e,c,h=cells.fit(vol,w,rounds=300)
    pickle.dump((lab,P,c,(lo,cz0*16,cx0*16)),open(f'centres_{lo}.pkl','wb')); print(w,'wrong',e,'of',lab.size,'regions',len(c))
