"""The normal noise of main (noise.rs), for arrays of points."""
import numpy as np
from common import *
G=np.array([[1,1,0],[-1,1,0],[1,-1,0],[-1,-1,0],[1,0,1],[-1,0,1],[1,0,-1],[-1,0,-1],[0,1,1],[0,-1,1],[0,1,-1],[0,-1,-1],[1,1,0],[0,-1,1],[-1,1,0],[0,-1,-1]],float)
class Perlin:
    def __init__(s,r):
        s.o=[r.double()*256 for _ in range(3)]; p=list(range(256))
        for i in range(256):
            j=r.int(256-i)+i; p[i],p[j]=p[j],p[i]
        s.p=np.array(p,np.int64)
    def __call__(s,x,y,z):
        x,y,z=x+s.o[0],y+s.o[1],z+s.o[2]; X,Y,Z=np.floor(x),np.floor(y),np.floor(z); a,b,c=x-X,y-Y,z-Z
        X,Y,Z=[v.astype(np.int64)&255 for v in(X,Y,Z)]; p=s.p; f=lambda t:t*t*t*(t*(t*6-15)+10)
        u,v,w=f(a),f(b),f(c)
        def g(i,j,k):
            h=p[(p[(p[(X+i)&255]+Y+j)&255]+Z+k)&255]&15; q=G[h]; return q[...,0]*(a-i)+q[...,1]*(b-j)+q[...,2]*(c-k)
        L=lambda t,m,n:m+t*(n-m)
        return L(w,L(v,L(u,g(0,0,0),g(1,0,0)),L(u,g(0,1,0),g(1,1,0))),L(v,L(u,g(0,0,1),g(1,0,1)),L(u,g(0,1,1),g(1,1,1))))
class Normal:
    def __init__(s,seed,name,first,amps):
        r=named(seed,name); s.parts=[s.octaves(r,first,amps) for _ in range(2)]
        nz=[i for i,a in enumerate(amps) if a]; n=nz[-1]-nz[0]+1; s.amp=5*n/(3*(n+1))
    def octaves(s,r,first,amps):
        lo,hi=r.long(),r.long(); n=len(amps); per=2.0**(n-1)/(2.0**n-1); out=[]
        for i,a in enumerate(amps):
            if a:
                c,d=md5pair(f'octave_{first+i}'); out.append((Perlin(Xo(lo^c,hi^d)),a*per,2.0**(first+i)))
            per*=.5
        return out
    def __call__(s,x,y,z):
        x,y,z=[np.asarray(v,float) for v in(x,y,z)]; F=337/331
        t=sum(a*p(x*f,y*f,z*f) for p,a,f in s.parts[0])+sum(a*p(x*F*f,y*F*f,z*F*f) for p,a,f in s.parts[1]); return t*s.amp
