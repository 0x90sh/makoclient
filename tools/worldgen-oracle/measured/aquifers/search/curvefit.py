"""Straight borders in the depth, by linear programming: value = a + b depth splits two states without exception."""
import numpy as np, io, contextlib
from scipy.optimize import linprog
with contextlib.redirect_stdout(io.StringIO()):
    from floodfit import *
t,wet,dry,L=states('cf1',2031); v=val('cf1',0,1.6,-5,t); k=t[:,1]>-40; lev=np.where(dry,t[:,4],9999)
S=wet&k&(~dry&(t[:,3]>=L)); E=~wet&k&(t[:,4]<L); M=wet&dry&k&(lev==L); d=300-t[:,1]
def line(lowmask,himask,lo,hi):
    q=(d>=lo)&(d<=hi); A=[];b=[]
    for x,y in zip(d[q&lowmask],v[q&lowmask]): A.append([-1,-x,1]); b.append(-y)
    for x,y in zip(d[q&himask],v[q&himask]): A.append([1,x,1]); b.append(y)
    r=linprog([0,0,-1],A_ub=A,b_ub=b,bounds=[(None,None),(None,None),(None,1)]); 
    if r.status: return None
    a,bb,g=r.x; out=[]
    for c in ([0,1,0],[0,-1,0]):
        s=linprog(c,A_ub=np.array(A)*[1,1,0],b_ub=b,bounds=[(None,None)]*3); out.append(s.x[1] if s.status==0 else None)
    return dict(a=a,b=bb,gap=g,slope=out,n=len(b))
for hi in (30,40,50,55,60,62,64,66,70,80): print('depth 4 to',hi,'E|L',line(E,M|S,4,hi),' L|S',line(E|M,S,4,hi))
print('always S at depths',sorted(set(d[S].tolist()))[:3],'E first at',d[E].min(),'L first at',d[M].min(), 'depth 0..5 lowest S values',[(x,round(float(v[S&(d==x)].min()),3)) for x in range(-4,9) if (S&(d==x)).any()],[(x,round(float(v[E&(d==x)].max()),3)) for x in range(0,12) if (E&(d==x)).any()])
