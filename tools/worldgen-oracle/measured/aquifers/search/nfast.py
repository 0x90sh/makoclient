"""The normal noise with one octave, for numba."""
import numpy as np, numba as nb
from noise import Normal
G=np.array([[1,1,0],[-1,1,0],[1,-1,0],[-1,-1,0],[1,0,1],[-1,0,1],[1,0,-1],[-1,0,-1],[0,1,1],[0,-1,1],[0,1,-1],[0,-1,-1],[1,1,0],[0,-1,1],[-1,1,0],[0,-1,-1]],np.float64)
@nb.njit(cache=True,inline='always')
def perlin(p,o,x,y,z):
    x+=o[0]; y+=o[1]; z+=o[2]; X,Y,Z=np.floor(x),np.floor(y),np.floor(z); a,b,c=x-X,y-Y,z-Z; X,Y,Z=int(X)&255,int(Y)&255,int(Z)&255
    u=a*a*a*(a*(a*6-15)+10); v=b*b*b*(b*(b*6-15)+10); w=c*c*c*(c*(c*6-15)+10); r=0.0
    for i in range(2):
        for j in range(2):
            for k in range(2):
                g=p[(p[(p[(X+i)&255]+Y+j)&255]+Z+k)&255]&15
                r+=(u if i else 1-u)*(v if j else 1-v)*(w if k else 1-w)*(G[g,0]*(a-i)+G[g,1]*(b-j)+G[g,2]*(c-k))
    return r
@nb.njit(cache=True)
def value(t,o,amp,f,x,y,z):
    return amp*(perlin(t[0],o[0],x*f,y*f,z*f)+perlin(t[1],o[1],x*f*(337/331),y*f*(337/331),z*f*(337/331)))
@nb.njit(parallel=True,cache=True)
def many(t,o,amp,f,x,y,z):
    r=np.empty(len(x))
    for i in nb.prange(len(x)): r[i]=value(t,o,amp,f,x[i],y[i],z[i])
    return r
def one(seed,name,octave):
    n=Normal(seed,'mako:'+name,octave,[1.0]); (a,wa,f),(b,wb,_)=n.parts[0][0],n.parts[1][0]
    return np.stack([a.p,b.p]),np.array([a.o,b.o]),n.amp*wa,f
if __name__=='__main__':
    from common import SEED
    x=np.random.default_rng(0).uniform(-99,99,(3,9)); print(np.abs(Normal(SEED,'mako:q',-5,[1.0])(*x)-many(*one(SEED,'q',-5),*x)).max())
