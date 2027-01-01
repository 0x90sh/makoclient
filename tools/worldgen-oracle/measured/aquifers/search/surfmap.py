"""For each offset (ox, oz): the smallest depth of a centre that is NOT at sea level, with the surface of that column.
A column that the server asks gives a clean bound; others give a low number."""
import sys; from nfast import *; from common import SEED
@nb.njit(parallel=True,cache=True)
def smap(T,O,amp,f,base,fac,cx,cy,cz,r,step,rnd,sub):
    n=2*r//step+1; M=np.empty((n,n))
    for i in nb.prange(n):
        for j in range(n):
            ox,oz=-r+i*step,-r+j*step; m=1e9
            for k in range(len(cx)):
                X,Z=cx[k]+ox,cz[k]+oz
                if rnd>1: X,Z=(X//rnd)*rnd+sub,(Z//rnd)*rnd+sub
                v=base+fac*value(T,O,amp,f,X,0.,Z)-cy[k]
                if v<m: m=v
            M[i,j]=m
    return M
spec={'ps1':(100.,-6),'ps2':(60.,-4)}
def maps(r,step,rnd=1,sub=0,names=('ps1','ps2')):
    M=None
    for nm in names:
        z=np.load(f'{nm}.npz'); t=z['t'].astype(np.int64); k=z['E']&(t[:,1]>-40); t=t[k]; f,o=spec[nm]
        m=smap(*one(SEED,f'{nm}_preliminary',o),150.,f,t[:,0],t[:,1],t[:,2],r,step,rnd,sub); M=m if M is None else np.minimum(M,m)
    return M
if __name__=='__main__':
    for rnd,sub in ((1,0),(4,0),(16,0),(16,8)):
        M=maps(96,4,rnd,sub); idx=np.argsort(-M.ravel())[:22]; print('rounded to',rnd,'+',sub); print('  ',[(int(-96+4*(i//49)),int(-96+4*(i%49)),round(float(M.ravel()[i]),2)) for i in idx])
