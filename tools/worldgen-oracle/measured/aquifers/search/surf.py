"""Sea level because of the surface: for which centres, if the surface is a known noise of x and z?"""
from readpos import *; from common import SEED
for nm,f,o in (('ps1',100.,-6),('ps2',60.,-4)):
    t=np.load(f'st/{nm}.npy'); S=(t[:,5]>0)&(t[:,7]==0); E=(t[:,5]==0); mix=(t[:,5]>0)&(t[:,7]>0); k=t[:,1]>-40
    print(nm,'S',(S&k).sum(),'E',(E&k).sum(),'mixed',(mix&k).sum(), t[mix&k][:5].tolist())
    P=lambda x,z:150+f*many(*one(SEED,f'{nm}_preliminary',o),x.astype(float),np.zeros(len(x)),z.astype(float)); p=P(t[:,0],t[:,2]); d=p-t[:,1]
    print('   depth at the centre: S up to',np.sort(d[S&k])[-5:],'E from',np.sort(d[E&k])[:5])
    np.savez(f'{nm}.npz',t=t,S=S,E=E)
