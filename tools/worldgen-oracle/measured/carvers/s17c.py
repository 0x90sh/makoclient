from s17b import *
def J(r,n): return r.int(n) if n>1 else 0     # a range of one value takes no draw
def very0(b): return lambda r:-64+J(r,J(r,J(r,N-b)+b)+b)
def last(b): return lambda r:-64+J(r,r.int(r.int(N-b)+b)+b)
def mid(b): return lambda r:-64+r.int(J(r,r.int(N-b)+b)+b)
def trap(q):
    k=(N-1-q)//2; return lambda r:-64+r.int(N-k)+r.int(k+1)
for s in(0,1):
    for n,f in(('no draw for one value, everywhere',very0),('only the last',last),('only the second',mid)): print(s,'very biased, inner 1:',n,diff(crop(worlds(s,8,1.1,f(1),1,F0,{})),real('providers',s,'very_biased_to_bottom0',8)),flush=True)
    print(s,'trapezoid',[diff(crop(worlds(s,8,1.1,trap(q),1,F0,{})),real('providers',s,f'trapezoid{i}',8)) for i,q in enumerate((0,50,101))],flush=True)
