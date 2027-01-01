import hashlib, numpy as np, os
M64=(1<<64)-1; M48=(1<<48)-1; A=0x5DEECE66D
SEED=20270101
def rotl(x,k): return ((x<<k)|(x>>(64-k)))&M64
class Xo:
    def __init__(s,lo,hi): s.lo,s.hi=lo&M64,hi&M64
    @staticmethod
    def from_seed(seed):
        l=(seed&M64)^0x6a09e667f3bcc909; h=(l+0x9e3779b97f4a7c15)&M64
        def mix(v):
            v=((v^(v>>30))*0xbf58476d1ce4e5b9)&M64; v=((v^(v>>27))*0x94d049bb133111eb)&M64; return v^(v>>31)
        return Xo(mix(l),mix(h))
    def long(s):
        l,h=s.lo,s.hi; n=(rotl((l+h)&M64,17)+l)&M64; h^=l
        s.lo=rotl(l,49)^h^((h<<21)&M64); s.hi=rotl(h,28); return n
    def double(s): return (s.long()>>11)*1.1102230246251565E-16
    def int(s,n):
        r=(s.long()&0xffffffff)*n
        if (r&0xffffffff)<n:
            t=((1<<32)-n)%n
            while (r&0xffffffff)<t: r=(s.long()&0xffffffff)*n
        return r>>32
def md5pair(name):
    d=hashlib.md5(name.encode()).digest(); return int.from_bytes(d[:8],'big'),int.from_bytes(d[8:],'big')
def world(seed):
    r=Xo.from_seed(seed); return r.long(),r.long()
def named(seed,name):
    lo,hi=world(seed); a,b=md5pair(name); return Xo(lo^a,hi^b)
class Java:
    def __init__(s,seed): s.s=(seed^A)&M48
    def next(s,b): s.s=(s.s*A+11)&M48; v=s.s>>(48-b); return v-(1<<b) if b==32 and v>>31 else v
    def long(s): return ((s.next(32)<<32)+s.next(32))&M64
    def int(s): return s.next(32)
def jhash(t):
    h=0
    for c in t.encode('utf-16-be')[1::2]: h=(h*31+c)&0xffffffff
    return h-(1<<32) if h>>31 else h
RUN=os.environ.get('AQRUN','')
def load(path):
    z=np.load(path); return {k:z[k] for k in z.files}
