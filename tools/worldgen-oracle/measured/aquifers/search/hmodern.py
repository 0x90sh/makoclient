"""The second generator: which long takes the position number, how, and with which top bits."""
import sys,itertools
from r1 import *
def draws(lo,hi,lon=1):
    def rot(x,k): return (x<<np.uint64(k))|(x>>np.uint64(64-k))
    return (rot(lo+hi,17)+lo)>>np.uint64(56)
def posnum(x,y,z,top):
    l=(((3129871*x+(1<<31))%(1<<32)-(1<<31))^(116129781*z)^y).astype(np.int64); f=l*l*42317861+l*11
    if top=='arithmetic': return (f>>16).astype(np.uint64)
    h=f.astype(np.uint64)>>np.uint64(16)
    return h if top=='logical' else ((h&np.uint64(0xffffffff)).astype(np.int32).astype(np.int64).astype(np.uint64) if top=='int32' else h)
def run(seed,name,path,modes):
    ch,k=table(path); g=named(seed,name); lo,hi=np.uint64(g.long()),np.uint64(g.long()); y=np.arange(k.shape[1])[:,None,None]-64; res={m:0 for m in modes}; tot=0
    for n,c in enumerate(ch):
        x=int(c[0])*16+np.arange(16)[None,None,:]; z=int(c[1])*16+np.arange(16)[None,:,None]; tot+=k[n].size
        for m in modes:
            h=posnum(x,y,z,m[0]); a,b=np.broadcast_to(lo,h.shape),np.broadcast_to(hi,h.shape)
            if m[1]=='lo xor': a=a^h
            if m[1]=='hi xor': b=b^h
            if m[1]=='lo plus': a=a+h
            if m[1]=='hi plus': b=b+h
            if m[1]=='both xor': a,b=a^h,b^h
            res[m]+=int((draws(a,b)!=k[n]).sum())
    return tot,res
if __name__=='__main__':
    modes=list(itertools.product(('arithmetic','logical','int32'),('lo xor','hi xor','lo plus','hi plus','both xor')))
    for i in range(12):
        tot,res=run(SEED,f'mako:r{i}',f'r1_modern_{i}',modes)
        if i==0: print(tot,*res.items(),sep='\n')
        modes=[m for m in modes if res[m]==0]; print(i,tot,'left',modes)
