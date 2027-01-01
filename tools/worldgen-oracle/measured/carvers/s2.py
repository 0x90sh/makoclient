import sys,csv,numpy as np,numba as nb
from lib import *; from lcg import jump
from t2 import blobs
LISTS=((19,97),(17,103),(16,109),(13,128),(11,127),(9,113),(7,107),(5,101)); LOW=-1000
ODD=[(19,0),(17,1),(13,3),(11,4),(9,5),(7,6),(5,7)]
def crt(res,mods):
    x,m=0,1
    for r,n in zip(res,mods): x+=m*(((r-x)*pow(m,-1,n))%n); m*=n
    return x%m,m
def marks(probe,s):
    L=[[(b[:,0].mean()+.5,b[:,2].mean()+.5,int(b[:,1].min()),int(b[:,1].max()),len(b)) for b in blobs(probe,s,f's{k}_{m}')] for k,m in LISTS]
    rows=[]
    for q in L[0]:
        r=[round(q[0],3),round(q[1],3)]
        for (k,m),l in zip(LISTS,L):
            n=[p for p in l if abs(p[0]-q[0])<1.2 and abs(p[1]-q[1])<1.2]
            if len(n)!=1 or not 4<=n[0][3]-n[0][2]+1<=5: break
            r+=[n[0][2],n[0][3]]
        else: rows.append(r)
    return sorted(rows)
@nb.njit(nogil=True,cache=True)
def scan(v0,step,top,band,lo,hi,ms,a,c,out):
    M=(1<<48)-1; n=0
    v=v0
    while v<1<<31:
        if (16*v)>>31==top:
            for low in range(1<<17):
                s=(v<<17)|low; t=(s*a+c)&M; w=t>>17; ok=True
                for i in range(8):
                    m=ms[i]
                    h=(m*w)>>31 if m==128 else w%m
                    if 2*h<lo[i]+hi[i]-2 or 2*h>lo[i]+hi[i]+2: ok=False;break
                if ok:
                    if n<len(out): out[n]=s
                    n+=1
        v+=step
    return n
def solve(r,ks):
    lo=np.array(r[2::2])-LOW; hi=np.array(r[3::2])-LOW
    band=[];l=[];h=[]
    for i,(k,m) in enumerate(LISTS):
        b=int((lo[i]+hi[i])/2+3)//(m+6); band.append(b); l.append(lo[i]-b*(m+6)); h.append(hi[i]-b*(m+6))
    v0,step=crt([band[i] for _,i in ODD],[n for n,_ in ODD]); res={}
    ms=np.array([m for _,m in LISTS]); out=np.zeros(64,np.int64)
    for k in ks:
        a,c=jump(k); n=scan(v0,step,band[2],0,np.array(l),np.array(h),ms,a,c,out); res[k]=[int(x) for x in out[:n]]
    return res
