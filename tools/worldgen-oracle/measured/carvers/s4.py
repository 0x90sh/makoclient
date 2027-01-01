import json,itertools
from lcg import *
def data(name):
    out={}
    for r in json.load(open(f'states-states-{name}.json')):
        if len(r[2])!=1 or len(r[2].get('1',[]))!=1: continue
        s=r[2]['1'][0]; a,c=jump(-1); xo=((s*a+c)&M)>>44; a,c=jump(2); zo=((s*a+c)&M)>>44
        # the chunk: the mark's middle is the corner + draw within 2.2 blocks
        out[(round((r[0]-xo)/16),round((r[1]-zo)/16))]=s
    return out
def solve_linear(D,j,un):
    """s = A cx + B cz + C mod 2^48, constants from three chunks, then all are checked"""
    a,c=jump(-j); V={k:((s*a+c)&M)^(A if un else 0) for k,s in D.items()}
    return V
def fit_add(V):
    ks=list(V); best=0
    # differences: A from two chunks in a row, B from two in a column
    As={};Bs={}
    for (x,z),v in V.items():
        if (x+1,z) in V: d=(V[(x+1,z)]-v)&M; As[d]=As.get(d,0)+1
        if (x,z+1) in V: d=(V[(x,z+1)]-v)&M; Bs[d]=Bs.get(d,0)+1
    return max(As.values()),max(Bs.values()),sum(As.values()),sum(Bs.values())
def low_bits(V,bits):
    """how many of the lowest bits are a function of (cx, cz) mod 2^bits"""
    good=0
    for b in range(1,bits+1):
        seen={}
        if all(seen.setdefault((x%(1<<b),z%(1<<b)),v%(1<<b))==v%(1<<b) for (x,z),v in V.items()): good=b
        else: break
    return good
if __name__=='__main__':
    for name in('seed2','seed-1'):
        D=data(name); print(name,len(D),'chunks')
        for j in range(0,17):
            for un in(0,1):
                V=solve_linear(D,j,un); print(' back',j,'unscrambled' if un else 'plain','same step in x,z (of):',fit_add(V),'low bits that follow the low bits of the chunk:',low_bits(V,10))
