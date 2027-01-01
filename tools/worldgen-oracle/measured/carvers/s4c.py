import itertools
from lcg import *
W={2:(0x72394b1ab9f8,0x459001105f17),-1:(0x6cb3708722c3,0x20168c4bff9e)}
U=(1<<64)-1
def cands(seed):
    """every number that the plan names, as name -> 64-bit value"""
    out={'seed':seed&U}
    for un in(0,1):   # seed scrambled by setSeed or used as the state itself
        r=Random(seed); 
        if un: r.s=seed&M
        v=[r.next(32) for _ in range(20)]; sg=[q-(1<<32) if q>>31 else q for q in v]
        for i in range(18):
            out[f'i32 {i} {un}']=sg[i]&U; out[f'u32 {i} {un}']=v[i]
            for j in(i+1,i+2):
                out[f'long {i},{j} {un}']=((sg[i]<<32)+sg[j])&U; out[f'joined {i},{j} {un}']=((v[i]<<32)|v[j])&U
                out[f'swapped {i},{j} {un}']=((sg[j]<<32)+sg[i])&U
    return out
def mods(v):
    yield 'as it is',v
    yield 'made odd by or',v|1
    yield 'doubled +1',(v*2+1)&U
    yield '/2*2+1 (towards 0)',((int((v-(1<<64) if v>>63 else v)/2) if False else (-(-(v-(1<<64))//2) if v>>63 else v//2))*2+1)&U
    yield 'shift 1, odd',(v>>1<<1|1)&U
    for t in(4,8,16): yield f'times {t}',(v*t)&U
    for t in(1,2,3,4,8,16): yield f'shifted right {t}',v>>t
    yield 'negated',(-v)&U
for w in(0,1):
    hit={}
    for s in W:
        for n,v in cands(s).items():
            for mn,q in mods(v):
                for xn,x in(('',0),(' xor seed',s&U)):
                    if ((q^x)&M)==W[s][w]: hit.setdefault((n,mn+xn),set()).add(s)
    print('AB'[w],hit)
